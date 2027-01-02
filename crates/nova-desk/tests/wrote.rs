//! Letters that the person writes, from two computers. The mailbox is on the laptop, and the window is at the studio.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::came::Id;
use nova_model::brain::Talk;
use nova_model::wrote::{Begins, DoLetter, Paper, Stage};
use uuid::Uuid;
use world::*;

const LAPTOP: usize = 1;

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl World {
    fn new() -> Self {
        let mut all = vec![Engine::new("Studio", 7), Engine::new("Laptop", 8)];
        for it in &mut all {
            it.calm = true;
            it.wrote = Some(vec![]);
        }
        let talk = Talk { id: 4, title: "The proof".into(), who: "Ada".into(), at: 10, worth: true, ..Talk::default() };
        all[LAPTOP].came = vec![Talk { feed: "mail:me".into(), ..talk }];
        all[LAPTOP].feeds = vec!["mail:me".into()];
        let mut w = Self { app: App::here(2, 1), all, rng: Rng(1) };
        w.rest();
        w.app.desk.look_at_came();
        w.rest();
        w
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    /// So much time goes by, and what is due then is done.
    fn after(&mut self, ms: i64) {
        self.app.now += ms;
        self.app.desk.time(self.app.now);
        if self.app.desk.writing_due().is_some_and(|at| at <= self.app.now) {
            self.app.desk.writing_turn();
        }
        self.rest();
    }

    fn begins(&mut self, how: Begins) -> Uuid {
        let of = (how != Begins::New).then(|| Id { on: self.all[LAPTOP].me.id, n: 4 });
        self.app.desk.begin_letter(how, of).unwrap()
    }

    fn types(&mut self, id: Uuid, words: &str) {
        self.app.desk.type_letter(id, |it| it.text = words.into());
    }

    fn text(&self, id: Uuid) -> &str {
        &self.app.desk.letter(id).unwrap().it.says.text
    }

    fn sent(&self) -> usize {
        self.all[LAPTOP].wrote_did.iter().filter(|it| matches!(it, DoLetter::Send { .. })).count()
    }
}

#[test]
fn an_answer_goes_from_the_computer_that_has_the_mailbox_and_nothing_goes_without_a_press() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    // One writes at once, and whom it goes to comes a moment later.
    w.types(id, "Page four is right.");
    w.rest();
    let it = w.app.desk.letter(id).unwrap();
    assert_eq!((&*it.it.says.to[0], &*it.it.says.text), ("Ada <ada@example.com>", "Page four is right."));
    w.after(1_000);
    let there = w.all[LAPTOP].wrote.as_ref().unwrap();
    assert_eq!(there[0].says.text, "Page four is right.", "it is kept there");
    assert!(w.all[0].wrote.as_ref().unwrap().is_empty());
    w.after(60_000);
    assert_eq!(w.sent(), 0, "nothing goes by itself");
    assert!(w.app.desk.send_letter(id));
    w.rest();
    let it = w.app.desk.letter(id).unwrap();
    assert!(matches!(it.it.stage, Stage::Holds(_)) && !it.is_draft());
    let left = it.until - w.app.now;
    assert!((9_000..=10_000).contains(&left), "{left}");
    // What the window keeps for when that one is away has none of it.
    let kept = w.app.disk.values().chain(w.app.soon.values().flatten());
    assert!(kept.into_iter().all(|it| !String::from_utf8_lossy(it).contains("Page four")));
}

#[test]
fn a_file_goes_to_the_other_computer_with_its_size_and_one_for_a_letter_nobody_wants_does_not() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.rest();
    assert!(w.app.desk.is_letter_far(id));
    w.app.desk.give_letter(id, "/here/prices.csv".into(), Some(vec![b'p'; 700_000]));
    let on_its_way: Vec<_> = w.app.desk.letter_gifts(id).collect();
    assert_eq!(on_its_way, [("prices.csv", 700_000)], "it is said before it goes");
    assert!(!w.app.desk.send_letter(id), "a letter does not go without its files");
    w.rest();
    assert_eq!(w.app.desk.letter_gifts(id).count(), 0);
    assert_eq!(w.app.desk.letter(id).unwrap().it.files, [Paper { name: "prices.csv".into(), size: 700_000 }]);

    let other = w.begins(Begins::Forward);
    w.rest();
    w.app.desk.give_letter(other, "/here/plan.pdf".into(), Some(vec![b'x'; 2_000_000]));
    // The first piece is on its way.
    w.app.act(&mut w.all);
    w.app.desk.drop_letter(other);
    w.rest();
    let had: usize = w.all[LAPTOP].given.values().map(Vec::len).filter(|n| *n != 700_000).sum();
    assert!(had < 2_000_000, "{had}: no more of it goes there");
    // What is there of it goes away with this: an engine keeps no file for a letter that it does not have.
    let clears = |it: &&DoLetter| matches!(it, DoLetter::File { id, path, gift: true } if *id == other && path == "/there/plan.pdf");
    assert_eq!(w.all[LAPTOP].wrote_did.iter().filter(clears).count(), 1, "{:?}", w.all[LAPTOP].wrote_did);
    assert!(w.app.desk.letter(other).is_none() && w.app.notes.len() == 1, "{:?}", w.app.notes);

    let light = w.begins(Begins::Forward);
    w.rest();
    assert!(!w.app.desk.letter_holds(light, "film.mov", 30_000_000));
    w.rest();
    assert!(w.app.notes.iter().any(|it| it.contains("film.mov") && it.contains("25 MB")), "{:?}", w.app.notes);
}

#[test]
fn words_that_were_typed_stay_when_the_line_breaks_and_an_older_look_does_not_take_them_back() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.types(id, "Page four");
    w.after(1_000);
    w.types(id, "Page four is right.");
    // Another look at the mailbox still has what was there before.
    w.app.desk.look_at_came();
    w.rest();
    assert_eq!(w.text(id), "Page four is right.");
    w.app.cut(&mut w.all, LAPTOP);
    w.app.desk.time(w.app.now + 1_000);
    w.app.now += 1_000;
    w.app.desk.writing_turn();
    let it = w.app.desk.letter(id).unwrap();
    assert_eq!((&*it.it.says.text, &*it.wrong), ("Page four is right.", "Laptop is offline"));
    w.rest();
    w.after(6_000);
    let it = w.app.desk.letter(id).unwrap();
    assert_eq!((&*it.it.says.text, &*it.wrong), ("Page four is right.", ""));
    assert_eq!(w.all[LAPTOP].wrote.as_ref().unwrap()[0].says.text, "Page four is right.");
}

/// Its words are on their way when the line breaks, and for more than a minute there is none. Nobody knows that the computer with
/// the mailbox is away, and the letter does not say it. It says how it stands for as long as they are not there, also when the
/// window has made a new line meanwhile.
#[test]
fn a_letter_does_not_say_of_a_computer_that_only_does_not_answer_that_it_is_away() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.rest();
    w.types(id, "Page four is right.");
    w.app.now += 1_000;
    w.app.desk.time(w.app.now);
    w.app.desk.writing_turn();
    let says = |w: &World| {
        let it = w.app.desk.letter(id).unwrap();
        assert_eq!(it.it.says.text, "Page four is right.");
        it.wrong.clone()
    };
    let goes_on = |w: &mut World, ms: i64| {
        for _ in 0..ms / 1_000 {
            w.app.now += 1_000;
            w.app.desk.time(w.app.now);
            w.app.desk.writing_turn();
        }
    };
    let road = w.app.road(LAPTOP);
    w.app.desk.hear(&road, nova_model::Down::Bye { words: nova_model::COMING.into() });
    goes_on(&mut w, 50_000);
    assert_eq!(says(&w), "", "they wait in the link, and it is back in a moment");
    goes_on(&mut w, 20_000);
    assert_eq!(says(&w), "Laptop isn't responding");
    w.app.link_anew(&mut w.all, LAPTOP);
    goes_on(&mut w, 50_000);
    assert_eq!(says(&w), "Connecting to Laptop");
    goes_on(&mut w, 20_000);
    assert_eq!(says(&w), "Laptop isn't responding");
    w.app.link_anew(&mut w.all, LAPTOP);
    w.rest();
    goes_on(&mut w, 1_000);
    assert_eq!(says(&w), "", "it is there again");
    goes_on(&mut w, 10_000);
    w.rest();
    assert_eq!(says(&w), "");
    assert_eq!(w.all[LAPTOP].wrote.as_ref().unwrap()[0].says.text, "Page four is right.", "it is kept there");
}

#[test]
fn a_press_on_send_ends_with_the_line_and_the_words_after_it_are_kept() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.rest();
    w.types(id, "Page four is right.");
    w.after(1_000);
    assert!(w.app.desk.send_letter(id));
    w.app.cut(&mut w.all, LAPTOP);
    let it = w.app.desk.letter(id).unwrap();
    assert!(it.is_draft() && !it.sends(), "the button is no longer grey");
    assert!(it.wrong.contains("Lost the connection to Laptop"), "{}", it.wrong);
    w.types(id, "Page five is wrong.");
    w.app.desk.look_at_came();
    w.after(6_000);
    w.app.desk.look_at_came();
    w.after(6_000);
    let said = w.app.notes.iter().filter(|it| it.contains("The proof") && it.contains("Lost the connection to Laptop"));
    assert_eq!(said.count(), 1, "{:?}", w.app.notes);
    // The computer is there again. Nothing went, the new words are there, and it says so.
    let there = &w.all[LAPTOP].wrote.as_ref().unwrap()[0];
    assert_eq!((there.stage, &*there.says.text), (Stage::Draft, "Page five is wrong."));
    let it = w.app.desk.letter(id).unwrap();
    assert_eq!((&*it.it.says.text, it.wrong.contains("Not sent")), ("Page five is wrong.", true), "{}", it.wrong);
    assert!(w.app.desk.send_letter(id));
    w.rest();
    assert!(matches!(w.app.desk.letter(id).unwrap().it.stage, Stage::Holds(_)));
    assert_eq!(w.app.desk.letter(id).unwrap().wrong, "");
}

/// The line breaks once more before the person pressed Send again. The letter goes on saying that this press did not arrive. It said
/// that the computer is away, and nothing took that back when it was there again. Who presses meanwhile hears why nothing goes.
#[test]
fn a_press_that_did_not_arrive_stays_said_when_the_line_breaks_once_more() {
    for presses in [false, true] {
        let mut w = World::new();
        let id = w.begins(Begins::Answer);
        w.rest();
        w.types(id, "Page four is right.");
        w.after(1_000);
        assert!(w.app.desk.send_letter(id));
        w.app.cut(&mut w.all, LAPTOP);
        for _ in 0..2 {
            w.app.desk.look_at_came();
            w.after(6_000);
        }
        let says = |w: &World| w.app.desk.letter(id).unwrap().wrong.clone();
        assert!(says(&w).contains("Not sent"), "{}", says(&w));
        w.app.cut(&mut w.all, LAPTOP);
        w.types(id, "Page five is wrong.");
        w.app.now += 6_000;
        w.app.desk.time(w.app.now);
        w.app.desk.writing_turn();
        assert!(says(&w).contains("Not sent"), "while it is away: {}", says(&w));
        if presses {
            assert!(!w.app.desk.send_letter(id));
            assert_eq!(says(&w), "Laptop is offline");
        }
        w.rest();
        w.after(6_000);
        w.after(6_000);
        assert_eq!(says(&w).contains("Not sent"), !presses, "when it is back: {}", says(&w));
        assert_eq!(says(&w).is_empty(), presses);
        assert_eq!(w.all[LAPTOP].wrote.as_ref().unwrap()[0].says.text, "Page five is wrong.", "it is kept there");
        assert!(w.app.desk.send_letter(id));
        w.rest();
        assert_eq!(says(&w), "");
    }
}

#[test]
fn a_letter_that_was_there_before_the_line_broke_says_so_when_it_is_back() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.rest();
    w.types(id, "Page four is right.");
    w.after(1_000);
    let says = w.app.desk.letter(id).unwrap().it.says.clone();
    assert!(w.app.desk.send_letter(id));
    w.app.cut(&mut w.all, LAPTOP);
    // Its engine had heard it, only the answer was lost.
    w.all[LAPTOP].hears_letter(DoLetter::Send { id, says });
    w.types(id, "Page five is wrong.");
    w.rest();
    w.app.desk.look_at_came();
    w.after(6_000);
    let it = w.app.desk.letter(id).unwrap();
    assert!(matches!(it.it.stage, Stage::Holds(_)), "{it:?}");
    assert_eq!((&*it.it.says.text, &*it.wrong), ("Page four is right.", ""));
}

#[test]
fn a_letter_without_its_names_gets_them_later_and_what_was_written_stands() {
    let mut w = World::new();
    w.all[LAPTOP].mute = true;
    let id = w.begins(Begins::All);
    w.rest();
    let it = w.app.desk.letter(id).unwrap();
    assert!(!it.begins && it.it.says.to.is_empty(), "one can write, and it is kept there");
    w.types(id, "Dear both");
    w.after(1_000);
    w.all[LAPTOP].mute = false;
    // One goes on writing while it is asked.
    w.types(id, "Dear both, hello");
    w.app.desk.begin_again(id);
    w.rest();
    w.after(1_000);
    let it = w.app.desk.letter(id).unwrap();
    assert_eq!((&*it.it.says.to, &*it.it.says.text), (&["Ada <ada@example.com>".to_owned()][..], "Dear both, hello"));
    let there = &w.all[LAPTOP].wrote.as_ref().unwrap()[0].says;
    assert_eq!((there.to.len(), &*there.text), (1, "Dear both, hello"));

    w.all[LAPTOP].mute = true;
    let on = w.begins(Begins::Forward);
    w.rest();
    w.types(on, "Look.\n\nFrom: Ada");
    w.after(1_000);
    w.all[LAPTOP].mute = false;
    w.app.desk.begin_again(on);
    w.rest();
    assert_eq!(w.text(on), "Look.\n\nFrom: Ada", "nothing stands there twice");
}

#[test]
fn words_for_a_computer_that_is_away_are_still_here_after_a_restart_and_go_there_later() {
    let mut w = World::new();
    let old = w.begins(Begins::Answer);
    w.rest();
    w.types(old, "Page four is right.");
    w.after(1_000);
    // The line breaks before that computer heard of the other one.
    let new = w.begins(Begins::Forward);
    w.all[LAPTOP].off = true;
    w.app.cut(&mut w.all, LAPTOP);
    w.types(old, "Page five is wrong.");
    w.types(new, "Look at page four.");
    w.after(1_000);
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!((w.text(old), w.text(new)), ("Page five is wrong.", "Look at page four."));
    assert!([old, new].iter().all(|it| w.app.desk.letter(*it).unwrap().is_kept()), "they stand in the list");
    let here = |w: &World| w.app.disk.values().any(|it| String::from_utf8_lossy(it).contains("Look at page four"));
    assert!(here(&w));

    w.all[LAPTOP].off = false;
    w.rest();
    (0..3).for_each(|_| w.after(6_000));
    let there: Vec<_> = w.all[LAPTOP].wrote.iter().flatten().map(|it| (it.id, &*it.says.text)).collect();
    assert_eq!(there, [(old, "Page five is wrong."), (new, "Look at page four.")]);
    w.app.flush();
    assert!(!here(&w), "its engine has them now, and nothing stays here");
}

#[test]
fn what_was_on_its_way_when_the_window_closed_is_not_written_over_newer_words() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.rest();
    w.types(id, "Page four");
    w.after(1_000);
    // The window closes at once, and the line loses what it said last.
    for (own, newer) in [("Page four is right.", ""), ("Page five is right.", "Page six, from the other computer")] {
        w.types(id, own);
        w.app.close_and_open(&mut w.all);
        w.app.link_anew(&mut w.all, LAPTOP);
        let there = &mut w.all[LAPTOP].wrote.as_mut().unwrap()[0];
        if !newer.is_empty() {
            (there.says.text, there.at) = (newer.into(), there.at + 9);
        }
        w.rest();
        w.app.desk.look_at_came();
        (0..2).for_each(|_| w.after(1_000));
        let want = if newer.is_empty() { own } else { newer };
        assert_eq!((w.text(id), &*w.all[LAPTOP].wrote.as_ref().unwrap()[0].says.text), (want, want));
    }
    w.app.desk.drop_letter(id);
    w.rest();
    w.app.flush();
    assert!(!w.app.disk.contains_key("wrote"), "of one that nobody wants nothing stays");
}

#[test]
fn a_draft_is_there_after_the_window_begins_anew_and_at_the_other_window() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.rest();
    w.types(id, "Page four is right.");
    w.after(1_000);
    w.app.close_and_open(&mut w.all);
    w.rest();
    w.app.desk.look_at_came();
    w.rest();
    assert_eq!(w.text(id), "Page four is right.");
    // It was thrown away at another window.
    w.all[LAPTOP].wrote.as_mut().unwrap().clear();
    w.app.desk.look_at_came();
    w.rest();
    assert!(w.app.desk.letter(id).is_none());
}

#[test]
fn a_letter_that_the_mailbox_does_not_take_is_a_draft_again_and_that_is_said() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.types(id, "Page four is right.");
    w.rest();
    assert!(w.app.desk.send_letter(id));
    w.rest();
    w.all[LAPTOP].wrote_wrong = "The mailbox does not know this address".into();
    w.all[LAPTOP].letters_go();
    w.app.desk.look_at_came();
    w.rest();
    let it = w.app.desk.letter(id).unwrap();
    assert!(it.is_draft() && it.it.says.text == "Page four is right.");
    // One reads something else by then.
    let said = w.app.notes.iter().filter(|it| it.contains("The proof") && it.contains("does not know this address"));
    assert_eq!(said.count(), 1, "{:?}", w.app.notes);
}

#[test]
fn who_is_known_at_either_computer_is_found_once() {
    let mut w = World::new();
    w.all[0].known = vec!["Ada Byron <ada@example.com>".into(), "Adam Oduya <adam@example.com>".into()];
    w.all[LAPTOP].known = vec!["Ada <Ada@example.com>".into(), "Nadia Marsh <nadia@example.com>".into()];
    w.app.desk.look_for_names("ad");
    w.rest();
    let found = w.app.desk.names_found();
    assert_eq!(found.iter().filter(|it| it.to_lowercase().contains("<ada@example.com>")).count(), 1, "{found:?}");
    assert!(found.iter().any(|it| it.contains("Adam")) && found.len() <= 3, "{found:?}");
    // Those of the words before go at once, and not only when the others are here.
    w.app.desk.look_for_names("nad");
    assert!(w.app.desk.names_found().iter().all(|it| it.contains("Nadia")), "{:?}", w.app.desk.names_found());
    w.app.desk.look_for_names("");
    assert!(w.app.desk.names_found().is_empty());
}

/// One letter goes on to somebody else and waits. An answer to it is a letter of its own.
#[test]
fn an_answer_does_not_land_in_the_letter_that_goes_on_to_somebody_else() {
    let mut w = World::new();
    let on = w.begins(Begins::Forward);
    w.rest();
    w.types(on, "Look at page two, Dan.");
    w.after(1_000);
    let answer = w.begins(Begins::Answer);
    w.rest();
    assert_ne!(answer, on);
    assert_eq!((w.text(on), w.text(answer)), ("Look at page two, Dan.", ""));
    assert_eq!(w.begins(Begins::All), answer, "that one is there already");
}

/// Its answer got lost, and when the line is back that computer names it no more, for it went long ago.
#[test]
fn a_letter_that_went_while_the_line_was_broken_is_not_called_one_that_did_not() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.rest();
    w.types(id, "Page four is right.");
    w.after(1_000);
    let says = w.app.desk.letter(id).unwrap().it.says.clone();
    assert!(w.app.desk.send_letter(id));
    w.app.cut(&mut w.all, LAPTOP);
    w.all[LAPTOP].hears_letter(DoLetter::Send { id, says });
    w.all[LAPTOP].letters_go();
    let went = w.all[LAPTOP].wrote.replace(vec![]).unwrap();
    w.rest();
    w.app.desk.look_at_came();
    w.after(100);
    let it = w.app.desk.letter(id).unwrap();
    assert_eq!((it.it.stage, &*it.it.says.text), (Stage::Unknown, "Page four is right."), "{it:?}");
    assert!(!it.wrong.contains("Not sent"), "{}", it.wrong);
    w.after(20_000);
    w.app.desk.look_at_came();
    w.after(20_000);
    let it = w.app.desk.letter(id).unwrap();
    assert_eq!((it.it.stage, &*it.it.says.text), (Stage::Unknown, "Page four is right."), "and its words stay here");
    // Its computer knows it still. A second press sends nothing twice.
    w.all[LAPTOP].wrote = Some(went);
    let sent = w.sent();
    assert!(w.app.desk.send_letter(id));
    w.rest();
    assert!(matches!(w.app.desk.letter(id).unwrap().it.stage, Stage::Sent(_)), "{:?}", w.app.desk.letter(id));
    assert_eq!(w.sent(), sent + 1);
}

/// Send was refused, and the next look came right after it.
#[test]
fn words_that_were_typed_just_before_a_refused_send_stay() {
    let mut w = World::new();
    let id = w.begins(Begins::Answer);
    w.rest();
    w.types(id, "Page four is right.");
    w.after(1_000);
    w.types(id, "Page four is right, and five is not.");
    w.app.desk.type_letter(id, |it| it.to = vec!["Ada".into()]);
    assert!(w.app.desk.send_letter(id));
    w.rest();
    w.app.desk.look_at_came();
    w.rest();
    let it = w.app.desk.letter(id).unwrap();
    assert_eq!((&*it.it.says.text, &*it.it.says.to), ("Page four is right, and five is not.", &["Ada".to_owned()][..]));
    assert!(it.wrong.contains("Ada isn't an email address"), "{}", it.wrong);
    w.after(10_000);
    let there = &w.all[LAPTOP].wrote.as_ref().unwrap()[0];
    assert_eq!((&*there.says.text, there.stage), ("Page four is right, and five is not.", Stage::Draft));
    assert!(
        w.app.desk.letter(id).unwrap().wrong.contains("Ada isn't an email address"),
        "it still says why it did not go"
    );
}

/// "Try again" brings the address for its answers, and the box shows that one. What the person changed meanwhile stands.
#[test]
fn the_address_that_comes_later_stands_in_the_box_unless_one_named_another() {
    for changes in [false, true] {
        let mut w = World::new();
        w.all[LAPTOP].mute = true;
        let id = w.begins(Begins::Answer);
        w.rest();
        w.all[LAPTOP].wrote.as_mut().unwrap()[0].says.to = vec!["ada@old.example".into()];
        w.all[LAPTOP].wrote.as_mut().unwrap()[0].at += 1;
        w.app.desk.look_at_came();
        w.rest();
        assert_eq!(w.app.desk.letter(id).unwrap().it.says.to, ["ada@old.example"]);
        w.all[LAPTOP].mute = false;
        w.types(id, "Page four");
        w.app.desk.begin_again(id);
        if changes {
            w.app.desk.type_letter(id, |it| it.to = vec!["dan@example.com".into()]);
        }
        w.rest();
        w.after(1_000);
        let to = if changes { "dan@example.com" } else { "Ada <ada@example.com>" };
        let it = w.app.desk.letter(id).unwrap();
        assert_eq!((&*it.it.says.to, &*it.it.says.text), (&[to.to_owned()][..], "Page four"));
        assert_eq!(w.all[LAPTOP].wrote.as_ref().unwrap()[0].says, it.it.says);
    }
}

/// Send was pressed while its mailbox still says to whom it goes. It goes as soon as that is there, and only to whom one
/// would think.
#[test]
fn a_press_on_send_waits_for_the_address() {
    for how in ["goes", "says nothing", "undo", "breaks"] {
        let mut w = World::new();
        w.all[LAPTOP].mute = how == "says nothing";
        let id = w.begins(Begins::Answer);
        w.types(id, "Page four is right.");
        assert!(w.app.desk.send_letter(id), "{how}: the press counts");
        assert!(w.app.desk.letter(id).unwrap().is_soon() && w.app.desk.has_letter_going(), "{how}");
        w.types(id, "Other words");
        if how == "undo" {
            w.app.desk.take_letter_back(id);
        } else if how == "breaks" {
            w.app.cut(&mut w.all, LAPTOP);
        }
        w.rest();
        w.after(6_000);
        let it = w.app.desk.letter(id).unwrap();
        assert!(!it.is_soon(), "{how}");
        assert_eq!(&*it.it.says.text, "Page four is right.", "{how}: what goes is what stood there");
        let goes = how == "goes";
        assert_eq!((matches!(it.it.stage, Stage::Holds(_)), w.sent()), (goes, usize::from(goes)), "{how}: {it:?}");
        let said = w.app.notes.iter().any(|it| it.contains("Not sent"));
        assert_eq!(said, matches!(how, "says nothing" | "breaks"), "{how}: {:?}", w.app.notes);
    }
}

/// The first one went while the line was broken, and one wrote other words since. They are not called sent, and they are
/// still here after the window was closed.
#[test]
fn words_written_after_a_letter_that_went_are_not_called_sent_and_stay() {
    for closes in [false, true] {
        let mut w = World::new();
        let id = w.begins(Begins::Answer);
        w.rest();
        w.types(id, "Page four is right.");
        w.after(1_000);
        let says = w.app.desk.letter(id).unwrap().it.says.clone();
        assert!(w.app.desk.send_letter(id));
        w.app.cut(&mut w.all, LAPTOP);
        w.all[LAPTOP].hears_letter(DoLetter::Send { id, says });
        w.all[LAPTOP].letters_go();
        let went = w.all[LAPTOP].wrote.replace(vec![]).unwrap();
        w.types(id, "Page five is wrong, too.");
        w.rest();
        w.app.desk.look_at_came();
        w.after(6_000);
        assert_eq!(w.app.desk.letter(id).unwrap().it.stage, Stage::Unknown);
        w.types(id, "Page five is wrong, and six.");
        w.after(6_000);
        assert_eq!(w.app.desk.letter(id).unwrap().wrong, "", "nothing new is known");
        if closes {
            w.app.close_and_open(&mut w.all);
            w.rest();
            w.app.desk.look_at_came();
            w.after(6_000);
        }
        let it = w.app.desk.letter(id).unwrap();
        assert_eq!((it.it.stage, &*it.it.says.text), (Stage::Unknown, "Page five is wrong, and six."), "{closes}");
        w.all[LAPTOP].wrote = Some(went);
        for _ in 0..2 {
            assert!(w.app.desk.send_letter(id));
            w.rest();
            w.after(6_000);
            let it = w.app.desk.letter(id).unwrap();
            assert_eq!((it.is_draft(), &*it.it.says.text), (true, "Page five is wrong, and six."), "{it:?}");
            assert!(it.wrong.contains("The first message was sent"), "{}", it.wrong);
        }
    }
}
