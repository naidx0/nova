//! What the person said and nobody has read stands at the box, and is changed there.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::*;

use crate::sees::World;

/// An agent at work, and these said behind it.
fn at_work(says: &[&str]) -> (World, ThingId) {
    let mut w = World::new(1);
    w.app.die();
    let t = w.thread(0, "Uploads");
    let run = Some(RunId(w.all[0].id()));
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Run });
    let first = w.all[0].item(t, run, Body::Words { text: "I look.".into(), done: true });
    w.all[0].write(vec![], vec![first]);
    w.rest();
    for text in says {
        w.app.desk.typed(t, text);
        w.app.desk.send(t, None);
        w.act();
        w.rest();
    }
    (w, t)
}

fn says(w: &World, t: ThingId) -> Vec<String> {
    w.app.desk.said_waiting(t).iter().map(|it| it.text.to_owned()).collect()
}

fn of(w: &World, t: ThingId, text: &str) -> ItemId {
    w.app.desk.said_waiting(t).iter().find(|it| it.text == text).unwrap_or_else(|| panic!("{text}")).item
}

/// Its agent takes it, as the engine writes it.
fn is_read(w: &mut World, t: ThingId, item: ItemId) {
    let mut it = w.all[0].file.items[&t].iter().find(|it| it.id == item).unwrap().clone();
    let Body::Said(said) = &mut it.body else { unreachable!() };
    said.sent = Sent::Taken;
    w.all[0].write(vec![], vec![it]);
    w.rest();
}

fn talk(w: &World, t: ThingId) -> usize {
    w.rows(t).iter().filter(|it| matches!(it, Is::Said(_))).count()
}

#[test]
fn what_waits_stands_at_the_box_and_goes_into_the_talk_once_it_is_read() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    assert_eq!((says(&w, t), talk(&w, t)), (vec!["One.".into(), "Two.".into()], 0));
    let one = of(&w, t, "One.");
    is_read(&mut w, t, one);
    assert_eq!((says(&w, t), talk(&w, t)), (vec!["Two.".into()], 1));
}

/// The host claimed One in its original place. Only the end of the previous
/// turn and Two fit in the first page when the window opens again.
#[test]
fn a_follow_up_stays_queued_when_the_start_is_on_an_older_page() {
    let (mut w, t) = at_work(&["One."]);
    let first = of(&w, t, "One.");
    let items = &w.all[0].file.items[&t];
    let previous = items[0].run;
    let mut one = items.iter().find(|it| it.id == first).unwrap().clone();
    let Body::Said(said) = &mut one.body else { unreachable!() };
    said.sent = Sent::Starting;
    one.run = Some(RunId(w.all[0].id()));
    let end = w.all[0].item(t, previous, Body::Ended(Ended::default()));
    w.all[0].write(vec![], vec![end, one]);
    w.all[0].change(t, |it| {
        it.at_it = Some(Pick { agent: "pretend".into(), model: None, effort: None });
    });
    w.rest();
    w.app.desk.typed(t, "Two.");
    w.app.desk.send(t, None);
    w.act();
    w.rest();
    let two = of(&w, t, "Two.");
    assert_eq!(says(&w, t), ["Two."]);
    w.all[0].page = 2;
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    assert!(w.app.desk.thing(t).unwrap().busy());
    assert_eq!(says(&w, t), ["Two."], "after reopening");
    assert_eq!(of(&w, t, "Two."), two);
    assert_eq!(talk(&w, t), 0);
    let active = w.app.desk.thing(t).unwrap().clone();
    w.all[0].change(t, |it| {
        it.mark = Mark::Idle;
        it.at_it = None;
    });
    w.rest();
    assert_eq!((says(&w, t).len(), talk(&w, t)), (0, 1), "the session stopped working");
    w.all[0].change(t, |it| {
        it.mark = active.mark;
        it.at_it = active.at_it;
    });
    w.rest();
    assert_eq!(says(&w, t), ["Two."]);
    w.app.desk.stop(t);
    w.act();
    w.rest();
    assert_eq!(w.app.desk.paper(t).text, "Two.", "Stop returns the queued words");
}

#[test]
fn a_first_message_on_an_older_page_is_not_queued_while_the_agent_starts() {
    let (mut w, t) = at_work(&[]);
    let run = w.all[0].file.items[&t][0].run;
    let end = w.all[0].item(t, run, Body::Ended(Ended::default()));
    // Include the preceding end so the window does not fetch the older page.
    let next = Some(RunId(w.all[0].id()));
    let word = w.all[0].item(t, next, Body::Words { text: "Done.".into(), done: true });
    let done = w.all[0].item(t, next, Body::Ended(Ended::default()));
    w.all[0].write(vec![], vec![end, word, done]);
    w.all[0].change(t, |it| it.mark = Mark::Idle);
    w.all[0].page = 3;
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    w.app.desk.typed(t, "Begin.");
    w.app.desk.send(t, None);
    assert_eq!((says(&w, t).len(), talk(&w, t)), (0, 1));
    w.act();
    // The host marks the session busy before a program claims this message.
    w.all[0].change(t, |it| it.mark = Mark::Working { work: Work::Think });
    w.rest();
    assert!(w.app.desk.thing(t).unwrap().busy());
    assert_eq!((says(&w, t).len(), talk(&w, t)), (0, 1), "waiting for the program");
    // After a plan limit the row can still name the old agent before a new claim.
    for line in ["Starting", words::SHORTENS] {
        w.all[0].change(t, |it| {
            it.at_it = Some(Pick { agent: "pretend".into(), model: None, effort: None });
            it.line = line.into();
        });
        w.rest();
        assert_eq!((says(&w, t).len(), talk(&w, t)), (0, 1), "{line}");
    }
    w.app.desk.stop(t);
    w.act();
    w.rest();
    assert!(w.app.desk.paper(t).text.is_empty());
}

/// The first message of a turn never was in the list.
#[test]
fn what_nothing_stands_before_is_in_the_talk_from_the_press_on() {
    let mut w = World::new(1);
    w.app.die();
    let t = w.thread(0, "Uploads");
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    w.app.desk.typed(t, "Begin.");
    w.app.desk.send(t, None);
    assert_eq!((says(&w, t).len(), talk(&w, t)), (0, 1));
    w.act();
    assert_eq!((says(&w, t).len(), talk(&w, t)), (0, 1));
    w.rest();
    assert_eq!((says(&w, t).len(), talk(&w, t)), (0, 1));
}

#[test]
fn one_is_changed_in_its_place_and_the_box_keeps_what_is_typed() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    w.app.desk.typed(t, "Meanwhile");
    let one = of(&w, t, "One.");
    assert!(w.app.desk.edit(t, one));
    w.act();
    w.rest();
    assert!(w.all[0].things().iter().any(|it| it.waiting.holds(one)), "its computer knows");
    w.app.desk.edited(t, |it| it.text = "One, and a half.".into());
    // Escape: as it was.
    w.app.desk.let_go(t);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["One.", "Two."]);
    assert!(w.app.desk.edit(t, one));
    w.app.desk.edited(t, |it| it.text = "One, and a half.".into());
    assert!(w.app.desk.keep_edit(t));
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["One, and a half.", "Two."]);
    assert_eq!(w.app.desk.paper(t).text, "Meanwhile");
    assert!(w.all[0].things().iter().all(|it| it.waiting.held.is_none()));
}

/// The half typed words are at its computer a moment later, and whoever is at another one goes on with them.
#[test]
fn what_is_typed_in_it_is_told_and_a_window_that_is_gone_asks_what_becomes_of_it() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let one = of(&w, t, "One.");
    w.app.desk.edit(t, one);
    w.act();
    w.rest();
    w.app.desk.edited(t, |it| it.text = "One, and a ha".into());
    w.app.now += 1_000;
    w.all[0].now = w.app.now;
    w.act();
    w.rest();
    let held = |w: &World| w.all[0].things().iter().find_map(|it| it.waiting.held.clone());
    assert_eq!(held(&w).unwrap().draft.text, "One, and a ha");

    // It goes, and comes back.
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    assert!(!w.app.desk.needs().contains(&Need::Waits(t)), "it may still be there");
    let at = held(&w).unwrap().at + waiting::SILENT;
    assert!(w.app.desk.due().is_some_and(|due| due <= at));
    (w.app.now, w.all[0].now) = (at, at);
    w.act();
    w.rest();
    assert!(w.app.desk.needs().contains(&Need::Waits(t)));
    let card = w.app.desk.card(Need::Waits(t), None).unwrap();
    assert_eq!(card.title, "You were changing this");
    assert_eq!(card.shows, Shows::Words("One, and a ha".into()));
    assert_eq!(says(&w, t), ["One.", "Two."], "nothing goes by itself");
    w.app.desk.goes_changed(t, true);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["One, and a ha", "Two."]);
    assert!(!w.app.desk.needs().contains(&Need::Waits(t)));
}

/// Read a moment before: the changed words stand in the box, once, and one line says why.
#[test]
fn words_that_come_too_late_are_in_the_box() {
    for told in [false, true] {
        let (mut w, t) = at_work(&["One."]);
        let one = of(&w, t, "One.");
        w.app.desk.edit(t, one);
        if told {
            w.act();
            w.rest();
        }
        w.app.desk.edited(t, |it| it.text = "Changed.".into());
        is_read(&mut w, t, one);
        w.app.desk.keep_edit(t);
        w.act();
        w.rest();
        assert_eq!(w.app.desk.paper(t).text, "Changed.", "told {told}");
        assert!(w.app.desk.edits(t).is_none() && says(&w, t).is_empty());
        assert!(w.all[0].things().iter().all(|it| it.waiting.held.is_none()));
    }
}

#[test]
fn they_change_places_and_are_joined_and_come_back() {
    let (mut w, t) = at_work(&["One.", "Two.", "Three."]);
    let [one, two, three] = ["One.", "Two.", "Three."].map(|it| of(&w, t, it));
    w.app.desk.step_waiting(t, three, false);
    w.act();
    assert_eq!(says(&w, t), ["One.", "Three.", "Two."], "at once");
    w.rest();
    assert_eq!(says(&w, t), ["One.", "Three.", "Two."]);
    w.app.desk.place_waiting(t, one, 9);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["Three.", "Two.", "One."]);
    w.app.desk.join_waiting(t, two);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["Three.\n\nTwo.", "One."]);
    assert!(w.app.desk.remove(t, three));
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], ""));
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["Three.\n\nTwo.", "One."]);
}

/// With the arrow out of the box: the last one, from there the one before, and down again.
#[test]
fn the_arrow_goes_through_them() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let [one, two] = ["One.", "Two."].map(|it| of(&w, t, it));
    let at = |w: &World| w.app.desk.edits(t).map(|it| it.0);
    assert!(w.app.desk.edit_next(t, false));
    assert_eq!(at(&w), Some(two));
    assert!(w.app.desk.edit_next(t, false));
    assert_eq!(at(&w), Some(one));
    assert!(!w.app.desk.edit_next(t, false), "there is none before it");
    assert_eq!(at(&w), Some(one));
    assert!(w.app.desk.edit_next(t, true));
    assert_eq!(at(&w), Some(two));
    assert!(!w.app.desk.edit_next(t, true));
    w.app.desk.edited(t, |it| it.text = "  ".into());
    assert!(!w.app.desk.keep_edit(t), "emptied it is gone");
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["One."]);
}

/// The same with numbers that one changed in an answer: taken back they are in that answer again, and its lines in no box.
#[test]
fn numbers_that_are_taken_back_come_into_no_box() {
    let answer = "```numbers\ntitle The party\nGuests | 10 to 60 by 2, *24\n*Together | Guests * €45\n```";
    let lines = "The party\nGuests | 30 | changed\nTogether | €1,350 | follows";
    let (mut w, t) = at_work(&["One."]);
    w.app.desk.draws_cards();
    w.all[0].add(t, Body::Words { text: answer.into(), done: true });
    w.rest();
    w.app.desk.say_back(t, lines, vec![]);
    w.act();
    w.rest();
    let given = of(&w, t, lines);
    assert!(w.app.desk.edit_next(t, false));
    assert_ne!(w.app.desk.edits(t).map(|it| it.0), Some(given), "the arrow passes over it");
    w.app.desk.let_go(t);
    w.app.desk.take_back(t, given);
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], ""));
    let is_answer = |it: &&Item| matches!(&it.body, Body::Words { text, .. } if text == answer);
    let row = w.all[0].file.items[&t].iter().find(is_answer).unwrap().id;
    let kept: Vec<_> = w.app.desk.in_cards(t, row).collect();
    assert!(kept.len() == 1 && kept[0].1.contains("Guests | 30 | changed"), "{kept:?}");
}

/// What was given to a card is changed in the card, and its lines are nothing that a person writes. The arrow passes over them,
/// and taken back they come into no box but into the card: from its agent, with a stop, and while its computer is away. When the
/// card is not here nothing else has them, so then they do.
#[test]
fn what_was_given_to_a_card_comes_into_no_box() {
    let card = "```ask\ntitle Before I begin\nWhich boxes? | any of Small, *Family\nOrder until | a day\n```";
    let lines = "Before I begin\nWhich boxes? | Small | changed\nOrder until | | left open";
    let (mut w, t) = at_work(&["One."]);
    w.app.desk.draws_cards();
    let one = of(&w, t, "One.");
    let gives = |w: &mut World| {
        w.app.desk.say_back(t, lines, vec![]);
        w.act();
        w.rest();
        of(w, t, lines)
    };
    let given = gives(&mut w);
    w.app.desk.take_back(t, given);
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], lines), "its card is not here");
    w.app.desk.typed(t, "");
    w.all[0].add(t, Body::Words { text: card.into(), done: true });
    w.rest();
    let given = gives(&mut w);
    assert_eq!(w.app.desk.joins(t, given), None, "in one message with other words its card would not know it");
    assert!(w.app.desk.edit_next(t, false));
    assert_eq!(w.app.desk.edits(t).map(|it| it.0), Some(one), "the arrow passes over it");
    assert!(!w.app.desk.edit_next(t, true));
    w.app.desk.let_go(t);
    w.app.desk.take_back(t, given);
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], ""));
    // Its window sends what is in the card, or changes it, and then it is as that says.
    let is_card = |it: &&Item| matches!(&it.body, Body::Words { text, .. } if text == card);
    let row = w.all[0].file.items[&t].iter().find(is_card).unwrap().id;
    let in_card = |w: &mut World| {
        let all: Vec<_> = w.app.desk.in_cards(t, row).map(|(nth, is)| (nth, is.contains("Small"))).collect();
        w.app.desk.fills_card(t, row, 0, None);
        all
    };
    assert_eq!(in_card(&mut w), [(0, true)]);
    gives(&mut w);
    w.app.desk.stop(t);
    w.act();
    w.rest();
    assert_eq!((says(&w, t).len(), w.app.desk.paper(t).text), (0, "One."), "what one wrote is back, and only that");
    assert_eq!(in_card(&mut w), [(0, true)], "after a stop");
    w.app.desk.typed(t, "");
    w.app.cut(&mut w.all, 0);
    w.app.desk.say_back(t, lines, vec![]);
    w.act();
    let given = of(&w, t, lines);
    w.app.desk.take_back(t, given);
    assert_eq!((says(&w, t).len(), w.app.desk.paper(t).text), (0, ""));
    assert_eq!(in_card(&mut w), [(0, true)], "it never left");
}

/// Its computer is away and has not heard of it: it is changed right here, and goes as it is now.
#[test]
fn one_that_never_left_is_changed_here() {
    let (mut w, t) = at_work(&["One."]);
    w.app.cut(&mut w.all, 0);
    w.app.desk.typed(t, "Two.");
    w.app.desk.send(t, None);
    w.act();
    let two = of(&w, t, "Two.");
    assert!(w.app.desk.edit(t, two));
    w.app.desk.edited(t, |it| it.text = "Two, changed.".into());
    w.app.desk.keep_edit(t);
    assert_eq!(says(&w, t), ["One.", "Two, changed."]);
    w.rest();
    assert_eq!(says(&w, t), ["One.", "Two, changed."]);
    let said =
        w.all[0].file.items[&t].iter().filter(|it| matches!(&it.body, Body::Said(it) if it.text.starts_with("Two")));
    assert_eq!(said.count(), 1);
}

/// A stop puts all of them back into the box, and of the one that is being changed the new words. Those are nowhere else,
/// so they are there at once, and the others come over them.
#[test]
fn a_stop_brings_the_changed_words_back_too() {
    let (mut w, t) = at_work(&["One.", "Two.", "Three."]);
    let two = of(&w, t, "Two.");
    w.app.desk.edit(t, two);
    w.app.desk.edited(t, |it| it.text = "Two, changed.".into());
    w.app.desk.stop(t);
    w.act();
    w.rest();
    assert_eq!(w.app.desk.paper(t).text, "One.\n\nThree.\n\nTwo, changed.");
}

/// Nova said that nothing there can be stopped, and once the line was back the messages were gone from their turn all the same.
#[test]
fn a_stop_that_is_given_up_takes_nothing_back_either() {
    let went = |w: &World| -> Vec<&'static str> {
        let is = |up: &Up| match up {
            Up::Do(it) if matches!(it.act, Act::TakeBack { .. }) => Some("back"),
            Up::Do(it) if matches!(it.act, Act::Stop { .. }) => Some("stop"),
            _ => None,
        };
        w.app.ups.iter().filter_map(is).collect()
    };
    let (both, box_of) =
        (|| vec!["One.".to_owned(), "Two.".into()], |w: &World, t| w.app.desk.paper(t).text.to_owned());
    for comes in [true, false] {
        let (mut w, t) = at_work(&["One.", "Two."]);
        w.app.link_anew(&mut w.all, 0);
        w.act();
        w.app.notes.clear();
        let pressed = w.app.now;
        w.app.desk.stop(t);
        w.act();
        if comes {
            w.rest();
            assert_eq!(went(&w), ["back", "back", "stop"], "none of them begins when the turn has ended");
        } else {
            w.app.now = pressed + 30_000;
            w.act();
            assert_eq!(w.app.notes, [words::no_stop(words::COMPUTER_SILENT)]);
            w.app.now += 2 * 60 * 60_000;
            w.rest();
            assert_eq!(went(&w), Vec::<&str>::new());
            assert_eq!((says(&w, t), box_of(&w, t)), (both(), String::new()), "as if nobody had pressed it");
            w.app.desk.stop(t);
            w.act();
            w.rest();
        }
        assert_eq!((says(&w, t), box_of(&w, t)), (vec![], "One.\n\nTwo.".into()), "the line came in time: {comes}");
    }
}

/// The new words are in the box at once. The message waits on as it was, and the next Stop brings its words back too.
#[test]
fn a_stop_that_is_given_up_loses_no_words_of_the_one_that_is_being_changed() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let two = of(&w, t, "Two.");
    w.app.desk.edit(t, two);
    w.app.desk.edited(t, |it| it.text = "Two, changed.".into());
    w.app.link_anew(&mut w.all, 0);
    w.act();
    w.app.desk.stop(t);
    w.app.now += 30_000;
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into(), "Two.".into()], "Two, changed."));
    w.app.desk.typed(t, "");
    w.app.desk.stop(t);
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec![], "One.\n\nTwo."));
}

/// The second is removed before the answer about the first has come. Neither is in the box, and Undo brings back each.
#[test]
fn two_that_are_removed_at_once_are_in_no_box_and_both_come_back() {
    let (mut w, t) = at_work(&["One.", "Two.", "Three."]);
    let [one, two] = ["One.", "Two."].map(|it| of(&w, t, it));
    assert!(w.app.desk.remove(t, one) && w.app.desk.remove(t, two));
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["Three.".into()], ""));
    w.app.desk.undo_removed(t);
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["One.", "Two.", "Three."]);
    // Waiting again it is as any other: a stop puts it into the box.
    w.app.desk.stop(t);
    w.act();
    w.rest();
    assert_eq!(w.app.desk.paper(t).text, "One.\n\nTwo.\n\nThree.");
}

/// Its computer has it, and the answer to that is still on its way.
#[test]
fn one_that_is_removed_right_after_it_was_sent_is_in_no_box() {
    let (mut w, t) = at_work(&["One."]);
    w.app.desk.typed(t, "Two.");
    w.app.desk.send(t, None);
    w.act();
    let two = of(&w, t, "Two.");
    assert!(w.app.desk.remove(t, two));
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], ""));
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["One.", "Two."]);
}

fn sends(w: &mut World, t: ThingId, text: &str) -> ItemId {
    w.app.desk.typed(t, text);
    w.app.desk.send(t, None);
    w.act();
    of(w, t, text)
}

fn changes(w: &mut World, t: ThingId, item: ItemId, to: &str) {
    assert!(w.app.desk.edit(t, item), "{to} {:?}", says(w, t));
    w.app.desk.edited(t, |it| it.text = to.into());
}

/// What its computer has of the person, as it is there now.
fn there(w: &World, t: ThingId) -> Vec<String> {
    let said = w.all[0].file.items[&t].iter().filter_map(|it| match &it.body {
        Body::Said(it) if it.sent != Sent::TakenBack => Some(it.text.clone()),
        _ => None,
    });
    said.collect()
}

/// The computer is back while one still writes. The old words do not go there, and neither do those behind them.
#[test]
fn one_that_is_changed_while_its_computer_comes_back_stays_here_until_that_is_done() {
    for end in ["keep", "let go", "remove"] {
        let (mut w, t) = at_work(&["One."]);
        w.app.cut(&mut w.all, 0);
        let two = sends(&mut w, t, "Two.");
        sends(&mut w, t, "Three.");
        changes(&mut w, t, two, "Two, changed.");
        w.rest();
        assert_eq!(there(&w, t), ["One."], "{end}");
        // What has nothing to do with it is not kept waiting.
        w.app.desk.rename(t, "Doors");
        w.rest();
        assert!(w.all[0].things().iter().any(|it| it.name == "Doors"), "{end}");
        match end {
            "keep" => _ = w.app.desk.keep_edit(t),
            "let go" => w.app.desk.let_go(t),
            _ => _ = w.app.desk.remove(t, two),
        }
        w.rest();
        let two = match end {
            "keep" => vec!["Two, changed."],
            "let go" => vec!["Two."],
            _ => vec![],
        };
        assert_eq!(there(&w, t), [vec!["One."], two, vec!["Three."]].concat(), "{end}");
    }
}

/// It went out and no answer came, so nobody knows whether its computer has it. The change is good for both.
#[test]
fn one_that_may_have_left_is_changed_on_both_sides_of_a_break() {
    for heard in [false, true] {
        for closes in [false, true] {
            let (mut w, t) = at_work(&["One."]);
            // A window that begins now knows nothing before this one, so it stands in the talk as the first of a turn.
            sends(&mut w, t, "Between.");
            let two = sends(&mut w, t, "Two.");
            if heard {
                w.all[0].hears_all();
                assert_eq!(there(&w, t), ["One.", "Between.", "Two."]);
            }
            w.app.cut(&mut w.all, 0);
            w.act();
            if closes {
                w.app.close_and_open(&mut w.all);
                w.app.desk.go(View::Thing(t));
                w.act();
            }
            let at = format!("heard {heard}, closes {closes}");
            changes(&mut w, t, two, "Two, changed.");
            w.app.desk.keep_edit(t);
            w.act();
            assert_eq!(says(&w, t).last().unwrap(), "Two, changed.", "{at}");
            // And once more, before anybody has heard of it.
            changes(&mut w, t, two, "Two, changed again.");
            w.app.desk.keep_edit(t);
            w.act();
            assert_eq!(says(&w, t).last().unwrap(), "Two, changed again.", "{at}");
            w.rest();
            assert_eq!(there(&w, t), ["One.", "Between.", "Two, changed again."], "{at}");
            assert_eq!((w.app.desk.paper(t).text, w.app.notes.len()), ("", 0), "{at}");
            assert!(w.all[0].things().iter().all(|it| it.waiting.held.is_none()), "{at}");
        }
    }
}

/// Removed when it may have left: nobody reads it, and it is in no box.
#[test]
fn one_that_may_have_left_is_removed_there_too() {
    let (mut w, t) = at_work(&["One."]);
    let two = sends(&mut w, t, "Two.");
    w.all[0].hears_all();
    w.app.cut(&mut w.all, 0);
    w.act();
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.app.desk.remove(t, two);
    w.act();
    w.rest();
    assert_eq!((there(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], ""));
}

/// The program ended while one was being changed. Another one cannot be, and that is said before anybody types.
#[test]
fn while_one_is_held_by_a_window_that_is_gone_the_press_on_another_says_so() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let [one, two] = ["One.", "Two."].map(|it| of(&w, t, it));
    changes(&mut w, t, one, "One, and a ha");
    w.act();
    w.rest();
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    w.app.notes.clear();
    assert!(!w.app.desk.edit(t, two));
    w.act();
    assert_eq!(w.app.notes, ["Another waiting message is still being changed."]);
    assert!(w.app.desk.edits(t).is_none());
    // The one itself can be taken up again, and then the other.
    assert!(w.app.desk.edit(t, one));
    w.act();
    w.rest();
    assert!(w.app.desk.edit(t, two));
    w.act();
    w.rest();
    assert!(w.all[0].things().iter().any(|it| it.waiting.holds(two)));
}

/// Another window holds one in the same moment. What was changed here is in the box, also when that is only a file, and no
/// field stays open unprotected.
#[test]
fn a_change_that_its_computer_refuses_ends_with_the_words_in_the_box() {
    for file in [false, true] {
        let (mut w, t) = at_work(&["One.", "Two."]);
        let [one, two] = ["One.", "Two."].map(|it| of(&w, t, it));
        let to = if file { "Two." } else { "Two, changed." };
        changes(&mut w, t, two, to);
        if file {
            w.app.desk.edited(t, |it| it.files.push("/tmp/prices.txt".into()));
        }
        let draft = waiting::Words { text: "One, there".into(), ..Default::default() };
        let held = waiting::Held {
            item: one,
            by: Default::default(),
            at: w.all[0].now,
            draft,
            done: false,
            read: false,
            was: None,
            kept: None,
        };
        w.all[0].change(t, |it| it.waiting.held = Some(Box::new(held)));
        w.act();
        w.rest();
        assert!(w.app.desk.edits(t).is_none());
        assert_eq!((w.app.desk.paper(t).text, says(&w, t)), (to, vec!["One.".into(), "Two.".into()]));
        assert_eq!(w.app.desk.paper(t).files.len(), usize::from(file));
    }
}

/// Each Undo is about another one, also while no agent has answered yet.
#[test]
fn undo_twice_brings_both_back_while_the_answers_are_on_their_way() {
    let (mut w, t) = at_work(&["One.", "Two.", "Three."]);
    let [one, two] = ["One.", "Two."].map(|it| of(&w, t, it));
    assert!(w.app.desk.remove(t, one) && w.app.desk.remove(t, two));
    w.app.desk.undo_removed(t);
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into(), "Two.".into(), "Three.".into()], ""));
}

/// Half typed while its computer is away, and the program ends. The old words do not go, and the new ones are in the box.
#[test]
fn what_was_typed_while_its_computer_was_away_is_there_after_a_restart() {
    let (mut w, t) = at_work(&["One."]);
    w.app.cut(&mut w.all, 0);
    let two = sends(&mut w, t, "Two.");
    changes(&mut w, t, two, "Two, and a ha");
    w.act();
    w.app.close_and_open(&mut w.all);
    w.app.desk.go(View::Thing(t));
    w.act();
    assert_eq!(w.app.desk.paper(t).text, "Two, and a ha");
    w.rest();
    assert_eq!((there(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], "Two, and a ha"));
    // Once a change is done, nothing of it is in the box after the next start.
    let two = sends(&mut w, t, "Two.");
    w.rest();
    w.app.cut(&mut w.all, 0);
    changes(&mut w, t, two, "Two, changed.");
    w.app.desk.keep_edit(t);
    w.act();
    w.app.close_and_open(&mut w.all);
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!((there(&w, t), w.app.desk.paper(t).text), (vec!["One.".into(), "Two, changed.".into()], ""));
}

/// Opened and left as it was, and its agent reads it in that moment. The box stays as it is.
#[test]
fn one_that_nobody_changed_is_not_put_into_the_box_when_it_is_read() {
    for open in [true, false] {
        let (mut w, t) = at_work(&["One."]);
        let one = of(&w, t, "One.");
        w.app.desk.edit(t, one);
        w.act();
        w.rest();
        if !open {
            w.app.die();
            w.app.desk.go(View::Thing(t));
            w.act();
            w.rest();
        }
        w.app.notes.clear();
        is_read(&mut w, t, one);
        assert_eq!((w.app.desk.paper(t).text, w.app.notes.len()), ("", 0), "open {open}");
        assert!(w.app.desk.edits(t).is_none());
        assert!(w.all[0].things().iter().all(|it| it.waiting.held.is_none()), "open {open}");
    }
}

/// Undo is about what was removed here, and not in another session.
#[test]
fn undo_brings_back_only_what_this_session_removed() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let one = of(&w, t, "One.");
    let other = w.thread(0, "Prices");
    assert!(w.app.desk.remove(t, one));
    w.act();
    w.rest();
    w.app.desk.undo_removed(other);
    w.act();
    w.rest();
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!((says(&w, t), w.app.notes.len()), (vec!["Two.".into()], 0));
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["One.", "Two."]);
}

/// It never left, so its words are in the box again, and there is no Undo that could be about another one.
#[test]
fn one_that_never_left_and_is_emptied_is_in_the_box_and_has_no_undo() {
    let (mut w, t) = at_work(&["One."]);
    w.app.cut(&mut w.all, 0);
    let two = sends(&mut w, t, "Two.");
    changes(&mut w, t, two, "");
    assert!(w.app.desk.keep_edit(t), "it is not gone");
    assert_eq!(w.app.desk.paper(t).text, "Two.");
}

/// Its computer came back while it was written in, so it is still here. The box has the new words, and those once.
#[test]
fn a_stop_brings_the_words_of_one_that_never_left_back_once() {
    let (mut w, t) = at_work(&["One."]);
    w.app.cut(&mut w.all, 0);
    let two = sends(&mut w, t, "Two.");
    changes(&mut w, t, two, "Two, changed.");
    w.rest();
    w.app.desk.stop(t);
    w.act();
    w.rest();
    assert_eq!((w.app.desk.paper(t).text, there(&w, t).len()), ("One.\n\nTwo, changed.", 0));
}

/// A stop is nothing that Undo is about: it goes on with what was removed before.
#[test]
fn undo_passes_over_what_a_stop_brought_back() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let [one, two] = ["One.", "Two."].map(|it| of(&w, t, it));
    assert!(w.app.desk.remove(t, one));
    w.act();
    w.rest();
    changes(&mut w, t, two, "Two, changed.");
    w.app.desk.stop(t);
    w.act();
    w.rest();
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    assert_eq!((there(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], "Two, changed."));
}

/// The arrow brings what the person typed. An answer comes without its question, what was given to a card not at all, and what is
/// not read yet does not come: sent once more it would be there twice.
#[test]
fn what_was_said_before_is_in_the_persons_own_words() {
    let (mut w, t) = at_work(&[]);
    let said = |text: &str, sent| {
        let (by, files) = (Who::Me, vec![]);
        Body::Said(Said {
            by,
            text: text.into(),
            files,
            pick: None,
            sent,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let all = [
        said("Look at the till.", Sent::Taken),
        said("You asked: Which colour?\nMy answer: Blue", Sent::Taken),
        said("Go on from where you were.", Sent::Taken),
        said("Before I begin\nWhich boxes? | Small | changed", Sent::Taken),
    ];
    let mut all: Vec<_> = all.into_iter().map(|it| w.all[0].item(t, None, it)).collect();
    let there = w.all[0].item(t, None, said("Not read yet.", Sent::Starting));
    all.push(Item { stands: Some(0), ..there });
    w.all[0].write(vec![], all);
    w.rest();
    for text in ["Blue", "Look at the till."] {
        assert!(w.app.desk.said_before(t, false));
        assert_eq!(w.app.desk.paper(t).text, text);
    }
}

/// The answers that go together after a break: the arrow brings the last one of them, and nothing that Nova put around it.
#[test]
fn of_two_answers_in_one_message_the_last_one_comes_back_into_the_box() {
    let (mut w, t) = at_work(&[]);
    let text = "You asked: Which colour?\nMy answer: Blue\n\nYou asked: Which size?\nMy answer: 40".into();
    let (by, sent, none) = (Who::Me, Sent::Taken, vec![]);
    let (answers, chosen) = (vec![], vec![]);
    let said = Said { by, text, files: none, pick: None, sent, answers, left_out: false, chosen };
    let item = w.all[0].item(t, None, Body::Said(said));
    w.all[0].write(vec![], vec![item]);
    w.rest();
    assert!(w.app.desk.said_before(t, false));
    assert_eq!(w.app.desk.paper(t).text, "40");
}

/// Enter was pressed on the new words, and the agent has not said yet whether it read the old ones.
#[test]
fn a_stop_brings_the_new_words_that_were_kept_and_did_not_go_yet() {
    for removed in [false, true] {
        let (mut w, t) = at_work(&["One.", "Two."]);
        let one = of(&w, t, "One.");
        let draft = waiting::Words { text: "One, changed.".into(), ..Default::default() };
        let held = waiting::Held {
            item: one,
            by: Default::default(),
            at: w.all[0].now,
            draft,
            done: true,
            read: false,
            was: None,
            kept: None,
        };
        w.all[0].change(t, |it| it.waiting.held = Some(Box::new(held)));
        w.rest();
        if removed {
            assert!(w.app.desk.remove(t, one));
            w.act();
            w.rest();
            assert_eq!(w.app.desk.paper(t).text, "");
            w.app.desk.undo_removed(t);
            assert_eq!(w.app.desk.paper(t).text, "One, changed.");
        } else {
            w.app.desk.stop(t);
            w.act();
            w.rest();
            assert_eq!(w.app.desk.paper(t).text, "Two.\n\nOne, changed.");
        }
        assert!(w.all[0].things().iter().all(|it| it.waiting.held.is_none()));
    }
}

/// Its agent has the old words and has not said yet whether it read them. The new ones stand there, and opened once more they
/// stay as they are, or become what it was at first when somebody types that.
#[test]
fn agreed_words_that_did_not_go_yet_stand_in_the_list_and_are_what_one_leaves_as_it_is() {
    for back in [false, true] {
        for escape in [false, true] {
            let (mut w, t) = at_work(&["One."]);
            let one = of(&w, t, "One.");
            w.app.desk.edit(t, one);
            w.act();
            w.rest();
            let mut held = w.all[0].things().iter().find_map(|it| it.waiting.held.clone()).unwrap();
            w.app.desk.let_go(t);
            w.act();
            w.rest();
            (held.draft.text, held.done) = ("One, changed.".into(), true);
            w.all[0].change(t, |it| it.waiting.held = Some(held));
            w.rest();
            assert_eq!(says(&w, t), ["One, changed."]);
            assert!(w.app.desk.edit(t, one));
            assert_eq!(w.app.desk.edits(t).unwrap().1.text, "One, changed.");
            w.act();
            w.rest();
            if back {
                w.app.desk.edited(t, |it| it.text = "One.".into());
            }
            if escape {
                w.app.desk.let_go(t);
            } else {
                w.app.desk.keep_edit(t);
            }
            w.act();
            w.rest();
            let is = if back && !escape { "One." } else { "One, changed." };
            assert_eq!(says(&w, t), [is], "back {back}, escape {escape}");
            assert!(w.all[0].things().iter().all(|it| it.waiting.held.is_none()));
        }
    }
}

/// Its computer is older and does not say what was kept. It goes on as before: the old words, and nothing stays held.
#[test]
fn with_a_computer_that_does_not_know_what_was_kept_all_goes_on_as_before() {
    let (mut w, t) = at_work(&["One."]);
    let one = of(&w, t, "One.");
    w.app.desk.edit(t, one);
    w.act();
    w.rest();
    w.all[0].change(t, |it| {
        let held = it.waiting.held.as_mut().unwrap();
        (held.draft.text, held.kept) = ("One, changed.".into(), None);
    });
    w.rest();
    assert_eq!(says(&w, t), ["One."]);
    w.app.desk.let_go(t);
    w.act();
    w.rest();
    assert_eq!(says(&w, t), ["One."]);
    assert!(w.app.desk.edits(t).is_none() && w.all[0].things().iter().all(|it| it.waiting.held.is_none()));
}

/// The window that kept them is gone, and the old ones were read. Whoever changes another one here gets them first.
#[test]
fn new_words_of_a_window_that_is_gone_are_not_lost_when_another_one_is_changed() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let [one, two] = ["One.", "Two."].map(|it| of(&w, t, it));
    let draft = waiting::Words { text: "One, changed.".into(), ..Default::default() };
    let at = w.all[0].now - 2 * waiting::SILENT;
    let held =
        waiting::Held { item: one, by: Default::default(), at, draft, done: true, read: true, was: None, kept: None };
    w.all[0].change(t, |it| it.waiting.held = Some(Box::new(held)));
    is_read(&mut w, t, one);
    assert!(w.app.desk.edit(t, two));
    w.act();
    w.rest();
    assert_eq!(w.app.desk.paper(t).text, "One, changed.");
    assert_eq!(w.app.desk.edits(t).map(|it| it.0), Some(two));
    assert!(w.all[0].things().iter().any(|it| it.waiting.holds(two)));
}

/// In somebody else's room one takes back what is one's own, and that is all.
#[test]
fn a_guest_gets_the_words_back_into_the_box() {
    for press in [false, true] {
        let (mut w, t) = at_work(&["One.", "Two."]);
        w.all[0].room = true;
        w.app.link_anew(&mut w.all, 0);
        w.rest();
        assert!(w.app.desk.is_guest(t));
        let two = of(&w, t, "Two.");
        assert_eq!(w.app.desk.joins(t, two), None);
        if press {
            assert!(!w.app.desk.remove(t, two), "there is no Undo for it");
        } else {
            assert!(w.app.desk.edit_next(t, false));
        }
        assert!(w.app.desk.edits(t).is_none());
        w.act();
        w.rest();
        assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into()], "Two."));
    }
}

/// Whoever came in from now on is not told who was chosen there before, and it is not theirs to choose.
#[test]
fn a_guest_who_is_not_told_who_answers_is_asked_to_choose_nobody_and_can_write() {
    let mut w = World::new(1);
    w.app.die();
    let t = w.thread(0, "Uploads");
    w.all[0].room = true;
    w.all[0].agents.clear();
    w.all[0].change(t, |it| it.kind = Kind::Thread { pick: None });
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert!(w.app.desk.is_guest(t));
    w.app.desk.typed(t, "Hello.");
    w.app.desk.send(t, None);
    w.act();
    w.rest();
    let said = |it: &Item| matches!(&it.body, Body::Said(said) if said.text == "Hello." && said.pick.is_none());
    assert!(w.all[0].file.items[&t].iter().any(said), "it waits for somebody to be chosen");
    assert_eq!(w.app.desk.pick_words(t), (String::new(), String::new()));
}

/// It has not been brought up to date and refuses every change. No field stays open, and no words are gone.
#[test]
fn a_computer_that_knows_no_changes_loses_no_words() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    w.all[0].old = true;
    let [one, two] = ["One.", "Two."].map(|it| of(&w, t, it));
    changes(&mut w, t, two, "Two, changed.");
    w.act();
    w.rest();
    assert!(w.app.desk.edits(t).is_none());
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into(), "Two.".into()], "Two, changed."));
    w.app.desk.typed(t, "");
    assert!(w.app.desk.remove(t, one));
    w.act();
    w.rest();
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["Two.".into()], "One."));
}

/// The window that kept them is gone, and nobody has to know that they exist: the list says it at once, and also when the
/// message that they were for is far above by now.
#[test]
fn new_words_that_came_too_late_stand_in_the_list_until_somebody_decides() {
    for (goes, far) in [(true, false), (false, false), (true, true)] {
        let (mut w, t) = at_work(&["One.", "Two."]);
        let one = of(&w, t, "One.");
        is_read(&mut w, t, one);
        let draft = waiting::Words { text: "One, changed.".into(), ..Default::default() };
        let item = if far { ItemId::new() } else { one };
        let held = waiting::Held {
            item,
            by: Default::default(),
            at: w.all[0].now,
            draft,
            done: true,
            read: true,
            was: None,
            kept: None,
        };
        w.all[0].change(t, |it| it.waiting.held = Some(Box::new(held)));
        w.rest();
        let late = |w: &World| w.app.desk.changed_late(t).map(|it| it.text.clone());
        assert_eq!(late(&w).as_deref(), Some("One, changed."));
        assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["Two.".into()], ""));
        assert!(!w.app.desk.needs().contains(&Need::Waits(t)), "it cannot go as it was");
        let words = w.app.desk.late_goes(t, goes).unwrap();
        assert_eq!((late(&w), w.app.desk.late_goes(t, goes)), (None, None), "a second press does nothing");
        w.act();
        w.rest();
        assert!(late(&w).is_none() && w.all[0].things().iter().all(|it| it.waiting.held.is_none()));
        let all = if goes { vec!["Two.".to_owned(), "One, changed.".into()] } else { vec!["Two.".into()] };
        assert_eq!(says(&w, t), all);
        if !goes {
            w.app.desk.late_back(t, &words);
            assert_eq!(w.app.desk.paper(t).text, "One, changed.");
        }
    }
}

/// Nova ended while a message was being changed, and its computer has the draft. Whatever the person does with that message
/// then, what they typed is somewhere: in the box, in what waits, or in what was read.
#[test]
fn what_was_typed_in_a_change_that_nova_ended_in_never_vanishes() {
    let mut lost = vec![];
    for does in ["stop", "remove"] {
        let (mut w, t) = at_work(&["One.", "Two."]);
        let one = of(&w, t, "One.");
        w.app.desk.edit(t, one);
        w.act();
        w.rest();
        w.app.desk.edited(t, |it| it.text = "One, and a half".into());
        w.app.now += 1_000;
        w.all[0].now = w.app.now;
        w.act();
        w.rest();
        w.app.die();
        w.app.desk.go(View::Thing(t));
        w.act();
        w.rest();
        let held = w.all[0].things().iter().find_map(|it| it.waiting.held.clone()).unwrap();
        assert_eq!((held.item, &*held.draft.text), (one, "One, and a half"), "its computer has it");
        w.app.now = held.at + 2 * waiting::SILENT;
        w.all[0].now = w.app.now;
        w.act();
        w.rest();
        if does == "stop" {
            w.app.desk.stop(t);
        } else {
            w.app.desk.remove(t, one);
        }
        w.act();
        w.rest();
        if does == "remove" {
            w.app.desk.undo_removed(t);
            w.act();
            w.rest();
        }
        let there = [vec![w.app.desk.paper(t).text.to_owned()], says(&w, t)].concat();
        let held = w.all[0].things().iter().any(|it| it.waiting.held.is_some());
        let read =
            w.all[0].file.items[&t].iter().any(|it| matches!(&it.body, Body::Said(it) if it.text.contains("half")));
        if !(held || read || there.iter().any(|it| it.contains("and a half"))) {
            lost.push((does, there));
        }
    }
    assert!(lost.is_empty(), "nowhere any more after: {lost:?}");
}

/// Removed while it is being changed, by its cross or its key: Undo brings back what stood there.
#[test]
fn undo_of_one_that_was_removed_while_it_was_changed_brings_the_new_words() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let one = of(&w, t, "One.");
    w.app.desk.edit(t, one);
    w.act();
    w.rest();
    w.app.desk.edited(t, |it| it.text = "One, and a half".into());
    w.app.desk.remove(t, one);
    w.act();
    w.rest();
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    let there = [vec![w.app.desk.paper(t).text.to_owned()], says(&w, t)].concat();
    assert!(there.iter().any(|it| it.contains("and a half")), "{there:?}");
}

/// Somebody else began it and is gone. "Send now" sends what stands there, and what they had typed is in the box.
#[test]
fn send_now_of_one_that_a_gone_window_was_changing_keeps_what_was_typed() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let one = of(&w, t, "One.");
    let draft = waiting::Words { text: "One, and a half".into(), ..Default::default() };
    let at = w.all[0].now - 2 * waiting::SILENT;
    let held =
        waiting::Held { item: one, by: Default::default(), at, draft, done: false, read: false, was: None, kept: None };
    w.all[0].change(t, |it| it.waiting.held = Some(Box::new(held)));
    w.rest();
    w.app.desk.send_now(t, one);
    assert_eq!(w.app.desk.paper(t).text, "One, and a half");
}

/// It was emptied on purpose, and Undo brings the message as it was before.
#[test]
fn undo_of_one_that_was_emptied_brings_what_it_was() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let one = of(&w, t, "One.");
    w.app.desk.edit(t, one);
    w.app.desk.edited(t, |it| it.text = "On".into());
    w.act();
    w.rest();
    w.app.desk.edited(t, |it| it.text = String::new());
    assert!(!w.app.desk.keep_edit(t));
    w.act();
    w.rest();
    w.app.desk.undo_removed(t);
    w.act();
    w.rest();
    assert_eq!((says(&w, t), w.app.desk.paper(t).text), (vec!["One.".into(), "Two.".into()], ""));
}

/// The last letters, a moment before its computer heard them.
#[test]
fn what_was_typed_right_before_the_end_is_in_the_box() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let one = of(&w, t, "One.");
    w.app.desk.edit(t, one);
    w.act();
    w.rest();
    w.app.desk.edited(t, |it| it.text = "One, and a half".into());
    w.act();
    assert!(w.all[0].things().iter().all(|it| it.waiting.held.as_ref().is_none_or(|it| it.draft.text == "One.")));
    // Whoever quits waits for the disk.
    w.app.flush();
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    assert_eq!(w.app.desk.paper(t).text, "One, and a half");
}

/// They are on their way to its computer, and nobody has heard that they came.
#[test]
fn what_is_on_its_way_at_the_end_is_in_the_box() {
    let (mut w, t) = at_work(&["One.", "Two."]);
    let one = of(&w, t, "One.");
    w.app.desk.edit(t, one);
    w.act();
    w.rest();
    w.app.desk.edited(t, |it| it.text = "One, and a half".into());
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    w.act();
    let was = w.all[0].things().into_iter().find(|it| it.id == t).unwrap().waiting;
    assert!(was.held.is_none_or(|it| it.draft.text == "One."), "it is not there yet");
    w.app.die();
    w.app.desk.go(View::Thing(t));
    w.act();
    w.rest();
    let there = [vec![w.app.desk.paper(t).text.to_owned()], says(&w, t)].concat();
    assert!(there.iter().any(|it| it.contains("and a half")), "{there:?}");
}

/// This window slept with them open, and another one sent them. They are said already, so they are not in the box again.
#[test]
fn new_words_that_another_window_sent_are_not_here_a_second_time() {
    for sent in [true, false] {
        let (mut w, t) = at_work(&["One."]);
        let one = of(&w, t, "One.");
        changes(&mut w, t, one, "One, changed.");
        w.act();
        w.rest();
        w.all[0].change(t, |it| it.waiting.held = None);
        let mut item = w.all[0].file.items[&t].iter().find(|it| it.id == one).unwrap().clone();
        let Body::Said(said) = &mut item.body else { unreachable!() };
        said.sent = Sent::Taken;
        let new = Said { text: "One, changed.".into(), sent: Sent::Waiting, ..said.clone() };
        let mut items = vec![item];
        if sent {
            items.push(w.all[0].item(t, None, Body::Said(new)));
        }
        w.all[0].write(vec![], items);
        w.rest();
        assert!(w.app.desk.edits(t).is_none());
        assert_eq!(w.app.desk.paper(t).text, if sent { "" } else { "One, changed." });
    }
}

/// A session that the words name stands in them, and is no chip beside them as well: after a stop, and after a restart while
/// the computer was away.
#[test]
fn what_changed_words_name_stands_in_them_and_nowhere_else() {
    for restart in [false, true] {
        let (mut w, t) = at_work(&[]);
        let prices = w.thread(0, "Prices");
        w.app.desk.go(View::Thing(t));
        w.act();
        w.rest();
        if restart {
            w.app.cut(&mut w.all, 0);
        }
        w.app.desk.attach(t, vec![format!("{}{prices}", tools::NAMED)]);
        let one = sends(&mut w, t, "Look at @Prices.");
        if !restart {
            w.rest();
        }
        assert!(w.app.desk.edit(t, one));
        w.app.desk.edited(t, |it| it.text = "Look at @Prices, all of it.".into());
        w.act();
        if restart {
            w.app.close_and_open(&mut w.all);
            w.app.desk.go(View::Thing(t));
            w.act();
        } else {
            w.app.desk.stop(t);
            w.act();
        }
        w.rest();
        let paper = w.app.desk.paper(t);
        assert_eq!((paper.text, paper.files), ("Look at @Prices, all of it.", &[][..]), "restart: {restart}");
        let named = w.app.desk.named(t, "Look at @Prices, all of it.");
        assert_eq!(named, [(8..15, format!("{}{prices}", tools::NAMED))], "it still goes along, restart: {restart}");
    }
}
