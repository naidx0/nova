//! What is known as panels: which there are, what stands first on each, and how much sessions were given of it day by day.

use crate::sees::World;
use nova_desk::{
    panels::{DAYS, Panel},
    whence::Known,
};
use nova_model::{Came, Given, GivenDay, Memory, MemoryId, Ms, Row as Fact};

const DAY: Ms = 24 * 3_600_000;
/// Noon on Wednesday, 30 December 2026.
const NOW: Ms = 1_798_632_000_000;
const TODAY: i64 = NOW / DAY;

fn world(computers: usize) -> World {
    let mut w = World::new(computers);
    w.app.now = NOW;
    w.all.iter_mut().for_each(|it| it.now = NOW);
    w.rest();
    w
}

fn knows(w: &mut World, on: usize, text: &str, ago: Ms, so: impl FnOnce(&mut Memory)) -> MemoryId {
    let id = MemoryId(w.all[on].id());
    let mut it = Memory::new(id, text.into(), None, None, NOW - ago);
    so(&mut it);
    w.all[on].write(vec![Fact::Memory(it)], vec![]);
    w.rest();
    id
}

fn of(folder: &str) -> impl FnOnce(&mut Memory) + use<> {
    let folder = folder.to_owned();
    move |it| it.folder = Some(folder)
}

fn asks(w: &mut World) {
    w.app.desk.ask_given();
    w.rest();
}

/// Each with its sentences.
fn reads(w: &World) -> Vec<(String, Vec<String>)> {
    let d = &w.app.desk;
    let words = |it: &Panel| it.rows.iter().map(|id| d.sentence_of(*id).unwrap().text.clone()).collect();
    d.panels().iter().map(|it| (it.of.name().to_owned(), words(it))).collect()
}

fn names(w: &World) -> Vec<String> {
    reads(w).into_iter().map(|it| it.0).collect()
}

#[test]
fn what_waits_comes_first_then_what_is_new_then_you_and_the_projects_by_use() {
    let mut w = world(1);
    let you = knows(&mut w, 0, "Short answers", 40 * DAY, |_| ());
    let mint = knows(&mut w, 0, "Mint is out", 30 * DAY, of("/work/shop"));
    let tide = knows(&mut w, 0, "Noon is the tide", 20 * DAY, of("/work/harbour"));
    let new = knows(&mut w, 0, "Count the till twice", DAY, of("/work/shop"));
    knows(&mut w, 0, "Pay at once", DAY, |it| it.came = Came::Outside { what: "a letter".into(), instead: None });
    w.all[0].times = Some(Given { of: vec![(you, 1), (mint, 2), (tide, 9), (new, 3)], days: vec![] });
    asks(&mut w);
    let all: Vec<(String, Vec<String>)> = [
        ("Waiting for your yes", vec!["Pay at once"]),
        ("New this week", vec!["Count the till twice"]),
        ("You", vec!["Short answers"]),
        ("harbour", vec!["Noon is the tide"]),
        ("shop", vec!["Count the till twice", "Mint is out"]),
    ]
    .map(|(name, rows)| (name.to_owned(), rows.into_iter().map(str::to_owned).collect()))
    .into();
    assert_eq!(reads(&w), all);
    let used: Vec<_> = w.app.desk.panels().iter().map(|it| it.used).collect();
    assert_eq!(used, [0, 3, 1, 9, 5]);
}

/// What is about the person is known on both of them, and what each gave to its sessions counts together.
#[test]
fn the_days_of_all_computers_count_together_and_are_asked_for_anew_when_something_was_given() {
    let mut w = world(2);
    let id = MemoryId(w.all[0].id());
    for (n, c) in w.all.iter_mut().enumerate() {
        c.write(vec![Fact::Memory(Memory::new(id, "Short answers".into(), None, None, NOW - 30 * DAY))], vec![]);
        let day = |day, times| GivenDay { folder: None, day, times };
        let days = vec![day(TODAY - 28, 50), day(TODAY - 27, 1), day(TODAY, 2 + n as u64), day(TODAY + 1, 70)];
        c.times = Some(Given { of: vec![(id, 3 + n as u64)], days });
    }
    w.rest();
    assert!(w.app.desk.given_due());
    asks(&mut w);
    let all = w.app.desk.panels();
    assert_eq!((all.len(), all[0].used), (1, 7));
    let mut days = [0; DAYS];
    (days[0], days[DAYS - 1]) = (2, 5);
    assert_eq!(all[0].days, days, "what is older, or of a clock that goes ahead, is on no day of these");
    assert!(!w.app.desk.given_due(), "nothing was given since");
    let mut it = Memory::new(id, "Short answers".into(), None, None, NOW - 30 * DAY);
    it.used = NOW;
    w.all[0].write(vec![Fact::Memory(it)], vec![]);
    w.rest();
    assert!(w.app.desk.given_due());
    asks(&mut w);
    assert!(!w.app.desk.given_due());
    w.app.now += DAY;
    w.rest();
    assert!(w.app.desk.given_due(), "another day, and the strip goes on by one");
}

/// It says nothing about days that it does not know, and is not asked again and again.
#[test]
fn an_older_engine_has_its_panels_without_days() {
    let mut w = world(1);
    w.all[0].times = None;
    knows(&mut w, 0, "Short answers", 30 * DAY, |_| ());
    asks(&mut w);
    let all = w.app.desk.panels();
    assert_eq!((names(&w), all[0].used, all[0].days), (vec!["You".to_owned()], 0, [0; DAYS]));
    assert!(!w.app.desk.given_due());
}

/// By this a project keeps its colour.
#[test]
fn a_project_keeps_its_number_when_others_come_and_when_others_are_used_more() {
    let mut w = world(1);
    knows(&mut w, 0, "Mint is out", 30 * DAY, of("/work/shop"));
    knows(&mut w, 0, "Noon is the tide", 20 * DAY, of("/work/harbour"));
    let nth =
        |w: &World, name: &str| w.app.desk.panels().iter().find(|it| it.of == Known::Project(name.into())).unwrap().nth;
    assert_eq!((nth(&w, "shop"), nth(&w, "harbour")), (0, 1));
    let tea = knows(&mut w, 0, "Tea at four", 0, of("/work/aprons"));
    w.all[0].times = Some(Given { of: vec![(tea, 9)], days: vec![] });
    asks(&mut w);
    assert_eq!((nth(&w, "shop"), nth(&w, "harbour"), nth(&w, "aprons")), (0, 1, 2));
}
