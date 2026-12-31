//! When something came into what is remembered: of the folders that somebody looks at, of all their computers, a few at a time.

use crate::sees::World;
use nova_model::{Memory, MemoryId, Moment, MomentBy, MomentChange, MomentId, MomentLine, Ms, Row as Fact};

const SHOP: &str = "/work/shop";

fn folders() -> Vec<Option<String>> {
    vec![Some(SHOP.into())]
}

fn moment(n: Ms) -> Moment {
    let change = MomentChange::Added { id: MemoryId::new(), text: format!("Shelf {n} is dry") };
    let did = vec![MomentLine { n: 0, change, back: false }];
    Moment { id: MomentId::new(), at: n, by: MomentBy::Person, folder: Some(SHOP.into()), did, until: None }
}

fn knows(w: &mut World, on: usize) {
    let id = MemoryId(w.all[on].id());
    let it = Memory::new(id, "Mint is out".into(), Some(SHOP.into()), None, w.app.now);
    w.all[on].write(vec![Fact::Memory(it)], vec![]);
    w.rest();
}

/// The person looks at it, as often as the page is drawn.
fn looks(w: &mut World) {
    for _ in 0..3 {
        if w.app.desk.moments_due(&folders()) {
            w.app.desk.ask_moments(&folders());
        }
        w.rest();
    }
}

fn ats(w: &World) -> Vec<(usize, Ms)> {
    w.app.desk.moments(&folders()).iter().map(|(h, it)| (*h, it.at)).collect()
}

#[test]
fn they_come_a_few_at_a_time_and_anew_when_something_changed() {
    let mut w = World::new(1);
    w.rest();
    w.all[0].moments = Some((1..=70).rev().map(moment).collect());
    knows(&mut w, 0);
    assert!(w.all[0].asked_moments.is_empty(), "nobody looks at it");
    looks(&mut w);
    assert_eq!((ats(&w).len(), ats(&w)[0], w.all[0].asked_moments.len()), (30, (0, 70), 1));
    for (many, asked) in [(60, 2), (70, 3), (70, 3)] {
        w.app.desk.ask_older_moments(&folders());
        w.app.desk.ask_older_moments(&folders());
        w.rest();
        assert_eq!((ats(&w).len(), w.all[0].asked_moments.len()), (many, asked));
    }
    assert!(ats(&w).is_sorted_by(|one, next| one.1 > next.1), "each of them once");
    // Something changed there, so all that one has is asked for anew.
    w.all[0].moments.as_mut().unwrap().insert(0, moment(71));
    knows(&mut w, 0);
    looks(&mut w);
    assert_eq!((ats(&w)[0], ats(&w).len(), w.all[0].asked_moments.len()), ((0, 71), 70, 4));
}

/// One computer is of before that. It is asked once, and what the other one knows shows all the same.
#[test]
fn those_of_all_computers_stand_together_and_an_older_one_has_none() {
    let mut w = World::new(3);
    w.rest();
    w.all[0].moments = Some(vec![moment(9), moment(5)]);
    w.all[1].moments = Some(vec![moment(7)]);
    w.all[2].moments = None;
    (0..3).for_each(|h| knows(&mut w, h));
    looks(&mut w);
    assert_eq!(ats(&w), [(0, 9), (1, 7), (0, 5)]);
    assert_eq!(w.all[2].asked_moments.len(), 1);
    // What was done on the other one is taken back there.
    let id = w.app.desk.moments(&folders())[1].1.id;
    w.app.desk.take_back_moment(1, id, Some(0), false);
    w.rest();
    assert!(w.all[1].moments.as_ref().unwrap()[0].did[0].back);
}

/// On Windows the engine writes a folder in its own way, and until it has answered a new sentence has the one that was
/// typed. It is one folder all the same, and is asked for once.
#[test]
fn a_folder_that_is_written_in_two_ways_has_each_moment_once() {
    let mut w = World::new(1);
    w.rest();
    w.all[0].moments = Some((1..=40).rev().map(moment).collect());
    knows(&mut w, 0);
    let both = [Some(SHOP.to_owned()), Some("\\work\\shop".to_owned()), Some("/Work/Shop/".to_owned())];
    let many = |w: &World| (w.app.desk.moments(&both).len(), w.all[0].asked_moments.len());
    assert!(w.app.desk.moments_due(&both) && !w.app.desk.moments_heard(&both));
    w.app.desk.ask_moments(&both);
    w.rest();
    assert_eq!(many(&w), (30, 1));
    assert!(!w.app.desk.moments_due(&both) && w.app.desk.moments_heard(&both));
    // Whichever way it is written, it is the same one.
    assert_eq!(ats(&w).len(), 30);
    w.app.desk.ask_older_moments(&both);
    w.rest();
    assert_eq!(many(&w), (40, 2));
}

/// What is about the person is on all of their computers, and after the update each of them noted all of it. A card is of what
/// happened, so it stands there once: from the computer where it was said. What only one of them did stays.
#[test]
fn what_two_computers_noted_of_the_same_sentence_stands_there_once() {
    let mut w = World::new(2);
    w.rest();
    (0..2).for_each(|at| knows(&mut w, at));
    let space = w.all[1].space("shop");
    let said = w.all[1].thread(space, "Letters");
    let line = |n, id, text: &str| {
        let change = MomentChange::Added { id, text: text.into() };
        MomentLine { n, change, back: false }
    };
    let (tea, cup) = (MemoryId::new(), MemoryId::new());
    let of = |at, by, did| Moment { id: MomentId::new(), at, by, folder: None, did, until: None };
    let by = MomentBy::Session(said);
    w.all[0].moments = Some(vec![
        of(9, by.clone(), vec![line(0, tea, "Tea is green")]),
        of(5, MomentBy::Person, vec![line(0, cup, "Cups are blue"), line(1, MemoryId::new(), "Only here")]),
    ]);
    w.all[1].moments = Some(vec![
        of(9, by, vec![line(3, tea, "Tea is green")]),
        of(5, MomentBy::Person, vec![line(4, cup, "Cups are blue")]),
    ]);
    w.rest();
    w.app.desk.ask_moments(&[None]);
    w.rest();
    let all = w.app.desk.moments(&[None]);
    let all: Vec<_> = all.iter().map(|(h, it)| (*h, it.did.iter().map(|it| it.n).collect::<Vec<_>>())).collect();
    assert_eq!(all, [(1, vec![3]), (0, vec![0, 1])]);
}
