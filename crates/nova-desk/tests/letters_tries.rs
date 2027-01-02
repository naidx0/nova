//! What the window knows of the files of letters, when their computer or their mailbox goes. #743, 80.
#![allow(clippy::unwrap_used)]

use crate::world::*;

use nova_desk::came::Id;
use nova_model::brain::{AskBrain, Attached, Entry, Kind, Talk};

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl World {
    fn new() -> Self {
        let mut it = Engine::new("Studio", 7);
        it.calm = true;
        it.make_nova();
        let mut world = Self { app: App::here(1, 1), all: vec![it], rng: Rng(1) };
        world.rest();
        world.has("mail:1", 1, "plan.pdf");
        world
    }

    /// Its mailbox brought this letter with this file, and nothing else is there.
    fn has(&mut self, feed: &str, talk: i64, name: &str) {
        let it = &mut self.all[0];
        it.came = vec![Talk {
            id: talk,
            title: "Plums".into(),
            who: "Ada".into(),
            at: 20,
            worth: true,
            feed: feed.into(),
            kind: Kind::Mail,
            ..Talk::default()
        }];
        it.came_said = vec![Entry { id: 7, who: "Ada".into(), text: "Ripe?".into(), ..Entry::default() }];
        it.came_files = vec![Attached { name: name.into(), bytes: 9, part: "2".into() }];
        self.app.desk.look_at_came();
        self.rest();
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn opens(&mut self, talk: i64) -> Vec<Attached> {
        let on = self.all[0].me.id;
        self.app.desk.open_talk(Id { on, n: talk });
        self.rest();
        self.app.desk.attached(on, 7).to_vec()
    }
}

/// Numbers of letters are given again when a mailbox went.
#[test]
fn the_files_of_a_letter_that_went_do_not_stand_under_another_one() {
    let mut w = World::new();
    assert_eq!(w.opens(1)[0].name, "plan.pdf");
    w.app.desk.shut_talk();
    w.has("mail:2", 2, "other.pdf");
    assert_eq!(w.opens(2)[0].name, "other.pdf");
}

/// The computer can be back after a night. Then nobody waits for that file any more.
#[test]
fn a_file_that_was_wanted_before_its_computer_went_does_not_open_by_itself_when_it_is_back() {
    let mut w = World::new();
    let file = w.opens(1).remove(0);
    let letter = Id { on: w.all[0].me.id, n: 7 };
    w.app.desk.wants_attached(letter, file);
    w.app.cut(&mut w.all, 0);
    assert!(!w.app.desk.is_wanted(letter.on, 7, "2"), "the window says that it is not on its way");
    w.app.now += 8 * 3_600_000;
    w.rest();
    let asked = w.all[0].came_did.iter().filter(|it| matches!(it, AskBrain::Attached { .. })).count();
    assert!(w.app.desk.takes_attached().is_none(), "it opens eight hours later, asked for {asked} times");
}

/// A wish lasts a minute, and only while its letter is open. Who is elsewhere by then hears it, and nothing opens over what
/// they do.
#[test]
fn a_file_that_comes_too_late_or_when_its_letter_was_left_opens_nothing() {
    for (waits, leaves, opens) in [(1_000, false, true), (61_000, false, false), (1_000, true, false)] {
        let mut w = World::new();
        let file = w.opens(1).remove(0);
        let letter = Id { on: w.all[0].me.id, n: 7 };
        w.app.desk.wants_attached(letter, file);
        if leaves {
            w.app.desk.shut_talk();
        }
        w.app.now += waits;
        w.rest();
        assert!(!w.app.desk.is_wanted(letter.on, 7, "2"), "it is here");
        assert_eq!(w.app.desk.takes_attached().is_some(), opens, "after {waits} ms, left: {leaves}");
        assert_eq!(w.app.notes.iter().any(|it| it == "plan.pdf is downloaded"), !opens, "{:?}", w.app.notes);
    }
}
