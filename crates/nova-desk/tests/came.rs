//! The one Inbox of a person with two computers. Each has what came in there, and counts its talks from one.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

use crate::world;

use nova_desk::HERE;
use nova_desk::came::Id;
use nova_model::brain::{AskBrain, DoFeed, DoTalk, How, Kind, Moved, Same, Stand, Talk};
use nova_model::servers::{Reach, Server, Works};
use nova_model::{Down, Get, HostId, Row, ServerId, Up};
use world::*;

fn talk(id: i64, title: &str, at: i64) -> Talk {
    Talk { id, title: title.into(), who: "Ada".into(), at, worth: true, ..Talk::default() }
}

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl World {
    /// Both have a talk with the number 1. The first computer is the one that this window is at.
    fn new(computers: usize) -> Self {
        Self::with(computers, |n| n as u64 + 7)
    }

    fn with(computers: usize, seed: impl Fn(usize) -> u64) -> Self {
        let names = ["Studio", "Laptop"];
        let engine = |n: usize| {
            let mut it = Engine::new(names[n], seed(n));
            it.calm = true;
            it.came = vec![talk(1, &format!("Of the {}", names[n]), 10 - n as i64)];
            it
        };
        let all = (0..computers).map(engine).collect();
        let mut world = Self { app: App::here(computers, 1), all, rng: Rng(1) };
        world.rest();
        world
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn cut(&mut self, at: usize) {
        self.app.cut(&mut self.all, at);
    }

    fn looks(&mut self) {
        self.app.desk.look_at_came();
        self.rest();
    }

    fn shows(&self) -> Vec<&str> {
        self.app.desk.came().talks().map(|it| &*it.title).collect()
    }

    /// The talk with this number on this computer.
    fn id(&self, at: usize, n: i64) -> Id {
        Id { on: self.all[at].me.id, n }
    }

    fn due(&self) -> bool {
        self.app.desk.came_due().is_some_and(|at| at <= self.app.now)
    }
}

#[test]
fn both_computers_are_one_list_and_what_is_done_reaches_the_one_whose_talk_it_is() {
    let mut w = World::new(2);
    w.looks();
    assert_eq!(w.shows(), ["Of the Studio", "Of the Laptop"]);
    let (studio, laptop) = (w.id(0, 1), w.id(1, 1));
    // It goes away before one presses, and is back a moment later.
    w.cut(1);
    w.app.desk.do_talks(vec![laptop], DoTalk::Done, "Done");
    assert_eq!(w.shows(), ["Of the Studio"], "at once, and only this one");
    w.rest();
    let done = AskBrain::Do { talks: vec![1], does: DoTalk::Done, how: How::default() };
    assert_eq!((&w.all[0].came_did[..], &w.all[1].came_did[..]), (&[][..], &[done.clone()][..]));
    assert_eq!(w.app.desk.came().just.as_ref().map(|it| &*it.words), Some("Done"));
    w.app.desk.undo_came();
    w.rest();
    assert_eq!((&w.all[0].came_did[..], &w.all[1].came_did[..]), (&[][..], &[done.clone(), AskBrain::Undo(1)][..]));
    // Both at once are one act for the person, and one press takes it back on both.
    w.looks();
    w.app.desk.do_talks(vec![studio, laptop], DoTalk::Done, "2 things done");
    w.rest();
    assert_eq!((&w.all[0].came_did[..], &w.all[1].came_did[2..]), (&[done.clone()][..], &[done][..]));
    w.app.desk.undo_came();
    w.rest();
    assert_eq!(
        (&w.all[0].came_did[1..], &w.all[1].came_did[3..]),
        (&[AskBrain::Undo(1)][..], &[AskBrain::Undo(3)][..])
    );
}

/// The line goes at once, and so quickly one also presses Undo.
#[test]
fn what_is_taken_back_before_its_answer_is_there_is_taken_back() {
    let mut w = World::new(1);
    w.looks();
    let id = w.id(0, 1);
    w.app.desk.do_talks(vec![id], DoTalk::Done, "Done");
    assert!(w.app.desk.came().just.is_none() && w.app.desk.may_undo_came());
    w.app.desk.undo_came();
    assert!(!w.app.desk.may_undo_came(), "once");
    w.rest();
    assert_eq!(
        w.all[0].came_did,
        [AskBrain::Do { talks: vec![1], does: DoTalk::Done, how: How::default() }, AskBrain::Undo(1)]
    );
    assert!(w.app.desk.came().just.is_none(), "nor is it offered again");
}

/// Undo while only one of two has said that it is done.
#[test]
fn what_one_of_two_has_done_and_the_other_not_yet_is_taken_back_on_both() {
    let mut w = World::new(2);
    w.looks();
    let both = vec![w.id(0, 1), w.id(1, 1)];
    w.app.desk.do_talks(both, DoTalk::Done, "2 things done");
    while w.app.desk.came().just.is_none() {
        w.app.act(&mut w.all);
        assert!(w.app.step(&mut w.all, 0, &mut w.rng), "the first never answers");
    }
    w.app.desk.undo_came();
    w.rest();
    let undone = |at: usize| w.all[at].came_did.iter().filter(|it| matches!(it, AskBrain::Undo(1))).count();
    assert_eq!((undone(0), undone(1)), (1, 1));
    assert!(!w.app.desk.may_undo_came());
}

/// One is slow or hangs. The other shows, and is asked again as always.
#[test]
fn a_computer_that_does_not_answer_holds_up_no_other() {
    let mut w = World::new(2);
    w.app.desk.look_at_came();
    while w.shows() != ["Of the Studio"] {
        w.app.act(&mut w.all);
        assert!(w.app.step(&mut w.all, 0, &mut w.rng), "it never answers: {:?}", w.shows());
    }
    w.app.now += 5_000;
    w.app.act(&mut w.all);
    assert!(w.due());
    let asked = |w: &World| w.app.ups.iter().filter(|it| matches!(it, Up::Get { get: Get::Inbox(_), .. })).count();
    let before = asked(&w);
    w.app.desk.look_at_came();
    w.app.act(&mut w.all);
    assert_eq!(asked(&w) - before, 1, "the slow one has the question already");
    w.rest();
    assert_eq!(w.shows(), ["Of the Studio", "Of the Laptop"]);
}

/// Of one only the newest came. What is older on the other would stand over what nobody has read yet.
#[test]
fn the_list_ends_where_one_computer_has_more_and_goes_on_from_there() {
    let mut w = World::new(2);
    w.all[0].came = (0..5).map(|n| talk(n + 1, &format!("new {n}"), 100 - n)).collect();
    w.all[1].came = vec![talk(1, "between", 99), talk(2, "old", 5)];
    w.app.desk.look_for(|look| look.count = 3);
    w.rest();
    assert_eq!(w.shows(), ["new 0", "new 1", "between", "new 2"]);
    assert!(w.app.desk.came().stream().unwrap().more);
    w.app.desk.look_for(|look| look.count = 10);
    w.rest();
    assert_eq!(w.shows(), ["new 0", "new 1", "between", "new 2", "new 3", "new 4", "old"]);
    assert_eq!(w.app.desk.came().stream().unwrap().open, 7);
}

/// Who waits on either computer is counted, and the numbers of the talks can be the same.
#[test]
fn who_waits_on_either_computer_needs_the_person() {
    let mut w = World::new(2);
    let waits = |title| vec![Talk { waits: true, ..talk(1, title, 1) }];
    let here = w.app.road(0);
    w.app.desk.hear(&here, Down::Waits(waits("Of the Studio")));
    w.app.desk.hear(&road(1), Down::Waits(waits("Of the Laptop")));
    assert_eq!((w.app.desk.needs_me(), w.app.desk.tells().len()), (2, 2));
    let laptop = w.id(1, 1);
    assert_eq!(w.app.desk.waiting_one(laptop).map(|it| &*it.title), Some("Of the Laptop"));
    w.app.desk.do_talks(vec![laptop], DoTalk::Done, "Done");
    assert_eq!(w.app.desk.waiting().map(|it| &*it.title).collect::<Vec<_>>(), ["Of the Studio"]);
}

/// Two windows, one at each computer. No clock goes on in between.
#[test]
fn what_is_done_at_one_computer_is_asked_for_at_once_at_the_other() {
    let mut w = World::new(2);
    let mut other = App::new(2, 2);
    other.settle(&mut w.all, &mut w.rng);
    other.desk.look_at_came();
    other.settle(&mut w.all, &mut w.rng);
    w.looks();
    assert!(other.desk.came_due().unwrap() > other.now, "nothing happened");
    let id = w.id(0, 1);
    w.app.desk.do_talks(vec![id], DoTalk::Done, "Done");
    w.rest();
    other.settle(&mut w.all, &mut w.rng);
    assert!(other.desk.came_due().unwrap() <= other.now);
    other.desk.look_at_came();
    other.settle(&mut w.all, &mut w.rng);
    assert_eq!(other.desk.came().talks().map(|it| &*it.title).collect::<Vec<_>>(), ["Of the Laptop"]);
}

/// Both have GitHub and talks with agents. That is one source each, and its switch counts on both.
#[test]
fn sources_with_the_same_name_are_one_and_a_switch_counts_on_both() {
    let mut w = World::new(2);
    w.all[0].feeds = vec!["github".into(), "agents".into()];
    w.all[1].feeds = vec!["agents".into()];
    w.looks();
    let keys: Vec<_> = w.app.desk.came().feeds().iter().map(|it| it.key.clone()).collect();
    assert_eq!(keys, ["github", "agents"]);
    w.app.desk.do_feed("agents", DoFeed::Agents(true));
    w.app.desk.do_feed("github", DoFeed::Agents(true));
    w.rest();
    assert_eq!((w.all[0].came_did.len(), w.all[1].came_did.len()), (2, 1));
}

/// 1 is another talk on each.
#[test]
fn the_other_computer_goes_on_when_one_goes_away_and_answers_only_for_its_own() {
    let mut w = World::new(2);
    w.looks();
    let (studio, laptop) = (w.id(0, 1), w.id(1, 1));
    w.app.desk.open_talk(laptop);
    w.rest();
    assert_eq!(w.app.desk.came().talk.as_ref().map(|it| it.0), Some(laptop));
    assert!(w.all[0].came_did.is_empty(), "nobody asked the other for it");
    // It goes with a question on its way.
    w.app.desk.look_at_came();
    w.cut(0);
    assert_eq!(w.shows(), ["Of the Studio", "Of the Laptop"], "what it had last is still there");
    let of = [studio, laptop].map(|id| w.app.desk.is_of(id));
    assert_eq!(of, [Some("Studio".to_owned()), None], "and says whose it is");
    w.all[1].came.insert(0, talk(2, "New", 20));
    w.app.now += 5_000;
    w.app.act(&mut w.all);
    while w.shows() != ["New", "Of the Studio", "Of the Laptop"] {
        if w.due() {
            w.app.desk.look_at_came();
        }
        w.app.act(&mut w.all);
        w.app.now += 1_000;
        w.app.step(&mut w.all, 1, &mut w.rng);
        assert!(w.app.now < 2_000_000, "it never answers: {:?}", w.shows());
    }
    w.rest();
    w.looks();
    assert_eq!((w.shows().len(), w.app.desk.is_of(studio)), (3, None));
}

#[test]
fn a_line_that_is_made_anew_is_asked_again() {
    let mut w = World::new(1);
    w.looks();
    w.app.desk.look_at_came();
    w.app.desk.bring_all();
    w.app.act(&mut w.all);
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert!(w.due() && !w.app.desk.came().busy);
}

/// The mailbox was removed while one looked at it. The list stood empty under a source that was not there.
#[test]
fn the_list_goes_to_everything_when_the_source_in_front_is_gone() {
    let mut w = World::new(1);
    w.all[0].feeds = vec!["agents".into(), "mail:1".into()];
    w.app.desk.look_for(|look| (look.feed, look.count) = (Some("mail:1".into()), 60));
    w.rest();
    assert_eq!(w.app.desk.came().look.feed.as_deref(), Some("mail:1"), "it is there");
    w.all[0].feeds.pop();
    w.looks();
    assert_eq!((&w.app.desk.came().look.feed, w.app.desk.came().feeds().len()), (&None, 1));
    assert_eq!(w.shows(), ["Of the Studio"]);
}

impl World {
    /// The Inbox was looked at, so what the other one has is kept here, and then that one falls asleep.
    fn laptop_sleeps(&mut self) {
        self.looks();
        self.cut(1);
    }

    /// The window ends and begins again, and the laptop is not there.
    fn begins_without_the_laptop(&mut self) {
        self.app.close_and_open(&mut self.all);
        self.without_the_laptop();
    }

    fn without_the_laptop(&mut self) {
        for _ in 0..2_000 {
            self.app.act(&mut self.all);
            self.app.step(&mut self.all, 0, &mut self.rng);
        }
    }

    fn done(&self, at: usize) -> usize {
        self.all[at].came_did.iter().filter(|it| matches!(it, AskBrain::Do { does: DoTalk::Done, .. })).count()
    }
}

/// A window that begins has nothing of it in its memory.
#[test]
fn what_a_computer_had_last_is_there_and_read_while_it_is_away() {
    let mut w = World::new(2);
    w.all[1].came.push(Talk { waits: true, ..talk(2, "Friday?", 4) });
    w.laptop_sleeps();
    w.begins_without_the_laptop();
    assert_eq!((w.shows(), w.app.desk.needs_me()), (vec!["Friday?", "Of the Laptop"], 1), "before anybody is asked");
    w.app.desk.look_at_came();
    w.without_the_laptop();
    assert_eq!(w.shows(), ["Friday?", "Of the Studio", "Of the Laptop"]);
    let laptop = w.id(1, 1);
    assert_eq!(w.app.desk.is_of(laptop), None, "as long as it may still answer nothing is marked");
    w.app.desk.hear(&road(1), Down::Bye { words: "It does not answer.".into() });
    assert_eq!(w.app.desk.is_of(laptop), Some("Laptop".to_owned()));
    w.app.desk.open_talk(laptop);
    let open = w.app.desk.came().talk.as_ref().map(|it| it.1[0].text.clone());
    assert_eq!(open.as_deref(), Some("All of Of the Laptop"));
    // Words are found in it, too, and nothing is where nothing fits.
    w.app.desk.look_for(|look| look.words = "friday".into());
    assert_eq!(w.shows(), ["Friday?"]);
    w.app.desk.look_for(|look| look.words = "all of friday plums".into());
    assert_eq!(w.shows(), [""; 0]);
}

/// Done and Later for a computer that is away: also when this window ends before that one is back, and once.
#[test]
fn what_is_done_while_a_computer_is_away_goes_out_once_when_it_is_back() {
    let mut w = World::new(2);
    w.laptop_sleeps();
    let laptop = w.id(1, 1);
    w.app.desk.do_talks(vec![laptop], DoTalk::Done, "Done");
    assert_eq!(w.app.desk.came().just.as_ref().map(|it| &*it.words), Some("Done"), "nobody waits for the laptop");
    w.app.act(&mut w.all);
    // The computer loses its power this moment.
    w.app.die();
    w.without_the_laptop();
    w.app.desk.look_at_came();
    w.without_the_laptop();
    assert_eq!(w.shows(), ["Of the Studio"], "it stays done here");
    assert_eq!(w.done(1), 0);
    w.rest();
    assert_eq!((w.done(0), w.done(1)), (0, 1));
    w.app.close_and_open(&mut w.all);
    w.rest();
    w.looks();
    assert_eq!((w.done(1), w.shows()), (1, vec!["Of the Studio"]), "and never again");
}

/// It heard of it, and this window ended before the answer came.
#[test]
fn what_was_done_but_never_confirmed_is_asked_again_and_done_once() {
    let mut w = World::new(2);
    w.looks();
    let laptop = w.id(1, 1);
    w.app.desk.do_talks(vec![laptop], DoTalk::Done, "Done");
    w.app.act(&mut w.all);
    while w.done(1) == 0 {
        assert!(w.app.step(&mut w.all, 1, &mut w.rng), "it never hears of it");
    }
    w.cut(1);
    w.app.act(&mut w.all);
    w.app.die();
    w.rest();
    assert_eq!((w.done(1), w.all[1].came_how.len()), (1, 1));
    w.app.desk.look_at_came();
    w.rest();
    assert_eq!(w.shows(), ["Of the Studio"]);
}

/// Somebody wrote in it meanwhile. That nobody has seen, so it is not put away.
#[test]
fn a_talk_in_which_something_came_meanwhile_is_not_done_unseen() {
    let mut w = World::new(2);
    w.laptop_sleeps();
    let laptop = w.id(1, 1);
    w.app.desk.do_talks(vec![laptop], DoTalk::Done, "Done");
    w.all[1].came[0].at += 1;
    w.rest();
    w.looks();
    assert_eq!(w.shows(), ["Of the Studio", "Of the Laptop"]);
}

#[test]
fn what_is_taken_back_while_its_computer_is_away_never_goes_out() {
    let mut w = World::new(2);
    w.laptop_sleeps();
    let laptop = w.id(1, 1);
    w.app.desk.do_talks(vec![laptop], DoTalk::Later(9_000_000), "Later");
    assert_eq!(w.shows(), ["Of the Studio"]);
    w.app.desk.undo_came();
    assert_eq!(w.shows(), ["Of the Studio", "Of the Laptop"]);
    w.rest();
    assert_eq!(w.all[1].came_did, []);
    w.looks();
    assert_eq!(w.shows(), ["Of the Studio", "Of the Laptop"]);
}

/// Whoever is no computer of the person any longer leaves nothing here.
#[test]
fn a_computer_that_is_forgotten_takes_its_letters_along() {
    let mut w = World::new(2);
    w.laptop_sleeps();
    let laptop = w.id(1, 1);
    w.app.desk.do_talks(vec![laptop], DoTalk::Seen, "");
    w.app.act(&mut w.all);
    w.app.flush();
    let kept = |w: &World| w.app.disk.keys().filter(|it| it.starts_with("came-")).count();
    assert_eq!(kept(&w), 2, "{:?}", w.app.disk.keys().collect::<Vec<_>>());
    w.app.desk.forget_computer(&road(1));
    w.app.act(&mut w.all);
    w.app.flush();
    assert_eq!(kept(&w), 0);
    w.app.desk.look_at_came();
    w.without_the_laptop();
    assert_eq!(w.shows(), ["Of the Studio"]);
}

/// An older Nova there refuses to give a copy. The list is as it was, and what is done reaches it.
#[test]
fn an_older_nova_on_the_other_computer_goes_on_as_before() {
    let mut w = World::new(2);
    w.all[1].came_old = true;
    w.looks();
    assert_eq!(w.shows(), ["Of the Studio", "Of the Laptop"]);
    assert_eq!(w.app.notes, [""; 0], "nobody is told of it");
    let laptop = w.id(1, 1);
    w.app.desk.do_talks(vec![laptop], DoTalk::Done, "Done");
    w.rest();
    assert_eq!(w.done(1), 1);
}

/// Nothing is kept or asked for as long as nobody opens the Inbox.
#[test]
fn nothing_is_asked_while_nobody_looks() {
    let mut w = World::new(2);
    w.app.now += 600_000;
    w.rest();
    let asked = w.app.ups.iter().filter(|it| matches!(it, Up::Get { get: Get::Inbox(_), .. })).count();
    assert_eq!(asked, 0);
}

impl World {
    /// Linear is connected on both, and the same thing came there, with another number on each.
    fn both_have_linear() -> Self {
        let mut w = Self::new(2);
        for (n, it) in w.all.iter_mut().enumerate() {
            it.feeds = vec!["linear".into()];
            let same = Talk {
                feed: "linear".into(),
                same: "nov-1".into(),
                kind: Kind::Service,
                waits: true,
                ..talk(2, "Ship it?", 20)
            };
            let id = 5 + n as i64;
            it.came = vec![Talk { id, ..same }, Talk { id: 1, ..it.came[0].clone() }];
            // And a thing between them that only one of the two has yet.
            if n == 0 {
                let only = Talk { feed: "linear".into(), same: "nov-2".into(), ..talk(7, "Only here yet", 15) };
                it.came.insert(1, only);
            }
        }
        w
    }

    fn stands(&self, at: usize, n: i64) -> Stand {
        self.all[at].came.iter().find(|it| it.id == n).unwrap().stand
    }

    /// Who waits, as an engine says when it begins.
    fn says_who_waits(&mut self) {
        for at in 0..self.all.len() {
            let all = self.all[at].came.iter().filter(|it| it.waits).cloned().collect();
            let road = self.app.road(at);
            self.app.desk.hear(&road, Down::Waits(all));
        }
    }
}

/// The same account on both: each thing is there once, and what is done with it is done on both.
#[test]
fn the_same_thing_on_both_computers_is_there_once_and_done_on_both() {
    let mut w = World::both_have_linear();
    w.looks();
    w.says_who_waits();
    assert_eq!(w.shows(), ["Ship it?", "Only here yet", "Of the Studio", "Of the Laptop"]);
    assert_eq!((w.app.desk.needs_me(), w.app.desk.came().feeds().len()), (1, 1));
    let (here, there) = (w.id(0, 5), w.id(1, 6));
    let waits = w.app.desk.waiting().next().unwrap().id;
    assert_eq!([here, there].map(|it| w.app.desk.stands_for(it)), [waits; 2]);
    let shown = w.app.desk.came().shown(here);
    assert_eq!(w.app.desk.came().shown(there), shown, "it stands in one place, whichever of the two one has open");

    w.app.desk.do_talks(vec![shown], DoTalk::Done, "Done");
    assert_eq!((w.shows()[0], w.app.desk.needs_me()), ("Only here yet", 0), "at once");
    w.rest();
    assert_eq!((w.stands(0, 5), w.stands(1, 6)), (Stand::Done, Stand::Done));
    assert_eq!((w.stands(0, 1), w.stands(1, 1)), (Stand::New, Stand::New), "and nothing else");
    assert_eq!(w.shows(), ["Only here yet", "Of the Studio", "Of the Laptop"]);
    w.app.desk.undo_came();
    w.rest();
    let back = |at: usize| w.all[at].came_did.iter().any(|it| matches!(it, AskBrain::Undo(_)));
    assert!(back(0) && back(1), "and it is taken back on both");
}

/// One of the two is away: the thing is still there once, and that one hears of it when it is back, once.
#[test]
fn what_is_done_with_the_same_thing_reaches_the_one_that_was_away_too() {
    let mut w = World::both_have_linear();
    w.looks();
    w.says_who_waits();
    w.cut(1);
    assert_eq!(w.shows(), ["Ship it?", "Only here yet", "Of the Studio", "Of the Laptop"]);
    let shown = w.app.desk.came().shown(w.id(1, 6));
    assert_eq!((shown, w.app.desk.is_of(shown)), (w.id(0, 5), None), "the one that is here stands for it");
    w.app.desk.do_talks(vec![shown], DoTalk::Done, "Done");
    w.without_the_laptop();
    assert_eq!((w.stands(0, 5), w.stands(1, 6)), (Stand::Done, Stand::New));
    assert_eq!((w.shows(), w.app.desk.needs_me()), (vec!["Only here yet", "Of the Studio", "Of the Laptop"], 0));
    w.rest();
    assert_eq!((w.stands(1, 6), w.done(1)), (Stand::Done, 1));
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!((w.done(0), w.done(1)), (1, 1));
}

/// One letter calls on one computer. Whoever cannot be asked, or is alone, calls as before.
#[test]
fn the_computer_that_the_person_is_at_is_the_one_that_calls() {
    let tells = |w: &World, id: Id| w.app.desk.tells_here(id);
    let mut alone = World::new(1);
    alone.all[0].came[0].waits = true;
    alone.says_who_waits();
    assert_eq!((tells(&alone, alone.id(0, 1)), alone.app.desk.came_unasked()), (Some(true), false));

    let verdict = |who: Option<usize>| {
        let mut w = World::both_have_linear();
        let who: Option<HostId> = who.map(|at| w.all[at].me.id);
        w.all.iter_mut().for_each(|it| it.came_tells = who);
        w.says_who_waits();
        let id = w.app.desk.waiting().next().unwrap().id;
        assert_eq!((tells(&w, id), w.app.desk.came_unasked()), (Some(true), false), "no letter calls at all");
        w.app.desk.call_for_all_or_not();
        assert_eq!((tells(&w, id), w.app.desk.came_unasked()), (None, true));
        w.app.desk.asks_who_tells(0);
        assert_eq!((tells(&w, id), w.app.desk.came_unasked()), (None, false), "it is asked once");
        w.rest();
        tells(&w, id)
    };
    assert_eq!([verdict(Some(0)), verdict(Some(1)), verdict(None)], [Some(true), Some(false), Some(true)]);

    // The one that was asked goes away before it says anything.
    let mut w = World::both_have_linear();
    w.says_who_waits();
    w.app.desk.call_for_all_or_not();
    let id = w.app.desk.waiting().next().unwrap().id;
    w.app.desk.asks_who_tells(0);
    w.cut(0);
    w.cut(1);
    assert_eq!(tells(&w, id), Some(true));
}

/// Each computer has a key of its own for the mailbox, and one wrote its address with a capital.
#[test]
fn the_same_mailbox_is_known_by_its_address() {
    let mut w = World::new(2);
    let of = ["cleo@example.com", "Cleo@Example.com", "ada@example.com"];
    let mut boxes = vec![];
    for (at, address) in [(0, of[0]), (1, of[1]), (1, of[2])] {
        let id = ServerId(w.all[at].id());
        let args = ["mcp", "mailbox", address, "imap", "smtp"].map(str::to_owned).to_vec();
        let it = Server {
            id,
            rev: 0,
            name: format!("mail-{}", boxes.len()),
            reach: Reach::Program { command: "nova".into(), args },
            keys: vec![],
            login: None,
            on: true,
            not_in: vec![],
            works: Works::Yes,
            tools: vec![],
            mail: Some(true),
            agents: false,
            inbox: false,
            thinks: false,
            writes: false,
            presses: false,
            apart: false,
            brings: vec![],
            trying: None,
            loading: false,
            made: 1,
        };
        assert!(it.reach.mailbox().is_some());
        w.all[at].write(vec![Row::Server(it)], vec![]);
        boxes.push(format!("mail:{id}"));
    }
    let letter = |id: i64, of: &str| Talk {
        feed: of.into(),
        same: "<a@example.com>".into(),
        kind: Kind::Mail,
        ..talk(id, "Keys", 20)
    };
    w.all[0].came = vec![letter(3, &boxes[0])];
    // The same letter went to two people, and both mailboxes are on the laptop.
    w.all[1].came = vec![letter(4, &boxes[1]), letter(5, &boxes[2])];
    w.all[0].feeds = vec![boxes[0].clone()];
    w.all[1].feeds = boxes[1..].to_vec();
    w.rest();
    w.looks();
    assert_eq!(w.shows().len(), 2, "once for each mailbox");
    let shown = w.app.desk.came().shown(w.id(0, 3));
    w.app.desk.do_talks(vec![shown], DoTalk::Done, "Done");
    w.rest();
    assert_eq!([w.stands(0, 3), w.stands(1, 4), w.stands(1, 5)], [Stand::Done, Stand::Done, Stand::New]);
    let named: Vec<_> = w.all.iter().flat_map(|it| &it.came_how).flat_map(|it| &it.0.same).collect();
    assert!(!named.is_empty() && named.iter().all(|it| it.source == of[0]), "{named:?}");
}

/// Ten thousand on each of two computers, and half of them are on both:
/// `cargo test --release -p nova-desk -- --ignored --nocapture ten_thousand_letters_on_each`.
#[test]
#[ignore = "a measurement"]
fn ten_thousand_letters_on_each() {
    let mut w = World::new(2);
    for (at, it) in w.all.iter_mut().enumerate() {
        it.feeds = vec!["linear".into()];
        let one = |n: i64| {
            let same = if n % 2 == 0 { format!("nov-{n}") } else { format!("{at}-{n}") };
            Talk { feed: "linear".into(), same, kind: Kind::Service, ..talk(n + 1, "Ship it?", 20_000 - n) }
        };
        it.came = (0..10_000).map(one).collect();
    }
    w.app.desk.look_for(|look| look.count = 10_000);
    w.looks();
    assert_eq!(w.app.desk.came().many(), 15_000);
    let mut took: Vec<f64> = (0..15)
        .map(|n| {
            let id = w.app.desk.came().nth(n).unwrap().id;
            let began = std::time::Instant::now();
            w.app.desk.do_talks(vec![id], DoTalk::Done, "Done");
            began.elapsed().as_secs_f64() * 1_000.0
        })
        .collect();
    took.sort_by(f64::total_cmp);
    println!("one is done and both lists are one again: {:.2} ms, middle {:.2} ms", took[0], took[7]);
    assert!(took[0] <= 8.0, "a picture may take no longer than that");
}

impl World {
    /// An agent on this computer puts a thing of Linear away, or takes that back.
    fn agent(&mut self, at: usize, n: i64, batch: i64, back: bool) {
        let it = self.all[at].came.iter_mut().find(|it| it.id == n).unwrap();
        it.stand = if back { Stand::New } else { Stand::Done };
        let same = vec![Same { source: "linear".into(), talk: it.same.clone(), at: it.at }];
        if back {
            self.all[at].came_moved.retain(|it| it.batch != batch);
            self.all[at].came_back.push((batch, batch));
        } else {
            self.all[at].came_moved.push(Moved { batch, at: 30, does: DoTalk::Done, same });
        }
    }

    /// The engine says who waits after everything that was done there.
    fn says(&mut self, at: usize) {
        let open = |it: &&Talk| it.waits && it.stand != Stand::Done;
        let all = self.all[at].came.iter().filter(open).cloned().collect();
        let road = self.app.road(at);
        self.app.desk.hear(&road, Down::Waits(all));
    }
}

/// An agent knows only its own computer. What it puts away there is put away on the other one, and comes back there, too.
#[test]
fn what_an_agent_sorts_reaches_the_same_thing_on_the_other_computer_and_so_does_taking_it_back() {
    let mut w = World::both_have_linear();
    w.looks();
    w.says_who_waits();
    w.rest();
    w.agent(1, 6, 2_000_000, false);
    w.says(1);
    w.rest();
    assert_eq!((w.stands(0, 5), w.done(0), w.done(1)), (Stand::Done, 1, 0));
    assert_eq!((w.stands(0, 1), w.app.desk.needs_me()), (Stand::New, 0));
    assert!(w.all[0].came_how.iter().all(|it| it.0.sorted == Some(30)), "it is no act of the person");
    assert!(w.app.desk.came().just.is_none(), "nor is it said as one");
    // It says who waits again and again, and another window asks, too.
    w.says(1);
    w.rest();
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!(w.done(0), 1, "once");

    w.agent(1, 6, 2_000_000, true);
    w.looks();
    w.says_who_waits();
    w.rest();
    assert_eq!((w.stands(0, 5), w.stands(1, 6)), (Stand::New, Stand::New));
}

/// The other computer is asleep. Its letter does not stand there as if nobody had put it away, and it hears of it later.
#[test]
fn what_an_agent_sorts_waits_for_the_computer_that_is_away() {
    let mut w = World::both_have_linear();
    w.looks();
    w.says_who_waits();
    w.rest();
    w.cut(1);
    w.agent(0, 5, 2_000_000, false);
    w.app.desk.look_at_came();
    w.says(0);
    w.without_the_laptop();
    assert_eq!(w.shows(), ["Only here yet", "Of the Studio", "Of the Laptop"]);
    assert_eq!((w.stands(1, 6), w.app.desk.needs_me()), (Stand::New, 0));
    w.app.close_and_open(&mut w.all);
    w.rest();
    assert_eq!((w.stands(1, 6), w.done(1)), (Stand::Done, 1));
}

/// Taken back before that one ever heard of it.
#[test]
fn what_an_agent_takes_back_while_a_computer_is_away_is_never_done_there() {
    let mut w = World::both_have_linear();
    w.looks();
    w.says_who_waits();
    w.rest();
    w.cut(1);
    w.agent(0, 5, 2_000_000, false);
    w.says(0);
    w.without_the_laptop();
    w.agent(0, 5, 2_000_000, true);
    w.says(0);
    w.without_the_laptop();
    w.rest();
    assert_eq!((w.stands(1, 6), w.done(1)), (Stand::New, 0));
}

/// Nothing of the kind is on both, so nobody is asked what agents did.
#[test]
fn computers_that_share_nothing_are_not_asked_what_agents_did() {
    let mut w = World::new(2);
    let asked = |w: &World| {
        w.app.ups.iter().filter(|it| matches!(it, Up::Get { get: Get::Inbox(AskBrain::Moved { .. }), .. })).count()
    };
    w.looks();
    w.says_who_waits();
    w.rest();
    assert_eq!(asked(&w), 0);
    let mut w = World::both_have_linear();
    w.looks();
    w.says_who_waits();
    w.rest();
    assert!(asked(&w) > 0);
}

/// The other computer has the lower number, so after a restart it stood first, and what is meant for this one went there.
#[test]
fn the_computer_that_one_sits_at_is_the_first_also_after_a_restart() {
    let mut w = World::with(2, |n| 9 - n as u64);
    assert!(w.all[1].me.id < w.all[0].me.id, "the other one is read first");
    for restart in 0..3 {
        let own = w.app.desk.own_computers();
        assert_eq!((own.len(), own[0].1.road), (2, Some(HERE)), "after {restart} restarts");
        w.app.close_and_open(&mut w.all);
        w.rest();
    }
}
