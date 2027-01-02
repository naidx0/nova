//! What agents made, as a window has it: the newest at once, and the older ones in parts.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{tools::Shape, *};
use world::*;

fn piece(n: i64, at: Ms) -> Piece {
    Piece {
        id: PieceId::new(),
        at,
        thing: ThingId::new(),
        item: ItemId::new(),
        from: "Shop".into(),
        is: Made::Shown { shape: Shape::Table, title: format!("sheet {n}") },
        name: format!("sheet {n}"),
        line: String::new(),
        topics: vec![],
        project: None,
        wish: None,
        outside: None,
        own: false,
        better: false,
        before: vec![],
        on: None,
        changed: 0,
        gone: false,
    }
}

struct World {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
}

impl World {
    /// The computer `n` has the things that were made at these times, the last of them first.
    fn new(all: &[Vec<Ms>]) -> Self {
        let made = |(n, times): (u64, &Vec<Ms>)| {
            let mut c = Engine::new("PC", n);
            (c.calm, c.part) = (true, 1000);
            let space = c.space("Shop");
            c.thread(space, "Sheets");
            c.made = times.iter().map(|at| piece(*at, *at)).collect();
            c
        };
        let mut w = Self { app: App::here(all.len(), 1), all: (7..).zip(all).map(made).collect(), rng: Rng(1) };
        w.rest();
        w
    }

    fn rest(&mut self) {
        self.app.settle(&mut self.all, &mut self.rng);
    }

    fn makes(&mut self, at: Ms) {
        self.all[0].made.insert(0, piece(at, at));
    }

    /// A session has come to an end, and the person looks.
    fn again(&mut self) {
        let talk = self.all[0].things().into_iter().find(Thing::is_thread).unwrap().id;
        self.all[0].change(talk, |it| it.touched += 1);
        self.rest();
        self.app.desk.ask_library();
        self.rest();
    }

    /// All that there is, a part at a time, as long as somebody looks.
    fn whole(&mut self) -> Vec<Ms> {
        for _ in 0..20 {
            if !self.app.desk.library_goes_on() {
                return self.times();
            }
            self.older();
        }
        panic!("it asks for ever");
    }

    fn older(&mut self) {
        self.app.desk.ask_older_library();
        self.rest();
    }

    /// When what a window can show was made.
    fn times(&self) -> Vec<Ms> {
        let from = self.app.desk.library_from().unwrap_or(Ms::MIN);
        self.app.desk.library().iter().map(|it| it.1.at).filter(|at| *at >= from).collect()
    }
}

#[test]
fn the_older_ones_come_in_parts_and_each_stands_there_once() {
    let whole: Vec<Ms> = (0..450).rev().collect();
    let mut w = World::new(std::slice::from_ref(&whole));
    w.app.desk.ask_library();
    w.rest();
    assert_eq!(w.times(), whole[..200]);
    w.older();
    assert_eq!(w.times(), whole[..400]);
    w.older();
    assert_eq!((w.times(), w.app.desk.library_from()), (whole.clone(), None));
    let asked = w.app.ups.len();
    w.older();
    assert_eq!(w.app.ups.len(), asked, "there is nothing more to ask for");
}

#[test]
fn what_is_new_comes_on_top_and_the_older_ones_that_are_here_stay() {
    let mut w = World::new(&[(0..450).rev().collect()]);
    w.app.desk.ask_library();
    w.rest();
    w.older();
    w.makes(450);
    w.again();
    assert_eq!(w.times(), (50..=450).rev().collect::<Vec<_>>());
    // So many are new that some between them and the older ones are not here: it begins anew.
    for at in 451..=800 {
        w.makes(at);
    }
    w.again();
    assert_eq!(w.times(), (601..=800).rev().collect::<Vec<_>>());
    while w.app.desk.library_from().is_some() {
        w.older();
    }
    assert_eq!(w.times(), (0..=800).rev().collect::<Vec<_>>());
}

/// One computer has older things here already than the other: between them something would come later.
#[test]
fn what_another_computer_has_not_said_yet_is_waited_for() {
    let mut w = World::new(&[(0..300).map(|n| 1_000 - n).collect(), (0..300).map(|n| 1_000 - 10 * n).collect()]);
    w.app.desk.ask_library();
    w.rest();
    let times = w.times();
    assert_eq!(times.last(), Some(&801), "the first one goes no further yet");
    while w.app.desk.library_from().is_some() {
        w.older();
    }
    assert_eq!(w.times().len(), 600);
}

/// Of the older ones, too, one goes and one is made anew while the window has them.
#[test]
fn what_is_gone_goes_among_the_older_ones_too() {
    let mut w = World::new(&[(0..450).rev().collect()]);
    w.app.desk.ask_library();
    w.rest();
    assert_eq!(w.whole().len(), 450);
    w.all[0].made.retain(|it| it.at != 100);
    let mut again = w.all[0].made.remove(300);
    let was = std::mem::replace(&mut again.at, 1_000);
    w.all[0].made.insert(0, again);
    w.again();
    let is: Vec<_> = std::iter::once(1_000).chain((0..450).rev().filter(|at| *at != 100 && *at != was)).collect();
    assert_eq!((w.whole(), w.app.desk.library_from()), (is, None));
}

/// The last one of the first part is deleted before the next part is asked for.
#[test]
fn it_goes_on_after_one_that_is_gone() {
    let mut w = World::new(&[(0..450).rev().collect()]);
    w.app.desk.ask_library();
    w.rest();
    w.all[0].made.retain(|it| it.at != 250);
    let state = w.app.desk.library_state();
    w.older();
    assert_ne!(w.app.desk.library_state(), state);
    assert_eq!(w.whole().len(), 450, "the one that was here is known to be gone only when it is looked for again");
    w.again();
    assert_eq!(w.whole(), (0..450).rev().filter(|at| *at != 250).collect::<Vec<_>>());
}

/// It does not hide what the others have, and is not asked for ever.
#[test]
fn an_older_nova_that_has_no_older_ones_to_give_is_done_without() {
    let mut w = World::new(&[(1_000..1_300).rev().collect(), (0..300).rev().collect()]);
    w.all[0].made_old = true;
    w.app.desk.ask_library();
    w.rest();
    assert_eq!(w.whole().len(), 200 + 300);
    assert_eq!(w.app.desk.library_from(), None);
    assert_eq!(w.app.desk.library_short(), Some("PC"), "it is said that there is more");
    // It was updated meanwhile.
    w.all[0].made_old = false;
    w.again();
    assert_eq!((w.whole().len(), w.app.desk.library_short()), (300 + 300, None));
}

/// With no more than one part there is nothing that an older one could keep back.
#[test]
fn an_older_nova_with_few_things_is_not_said_to_have_more() {
    let mut w = World::new(&[(0..5).rev().collect()]);
    w.all[0].made_old = true;
    w.app.desk.ask_library();
    w.rest();
    assert_eq!((w.whole().len(), w.app.desk.library_short()), (5, None));
}

/// Of a computer that is away only the names are known here.
#[test]
fn it_is_said_whose_files_were_not_looked_through() {
    let mut w = World::new(&[vec![1], vec![2]]);
    let on = Some((HostId::new(), "Studio".to_owned()));
    w.all[0].made[0].on = on;
    w.app.desk.ask_library();
    w.rest();
    assert!(w.app.desk.find_misses().is_empty(), "nobody looks for anything");
    w.app.desk.find_made("tea");
    w.rest();
    assert_eq!(w.app.desk.find_misses(), ["Studio"]);
}

/// While only the line to it is made anew nobody knows that it is away.
#[test]
fn a_computer_whose_line_is_made_anew_is_not_called_away_by_a_search() {
    let mut w = World::new(&[vec![1], vec![2]]);
    w.app.desk.ask_library();
    w.rest();
    w.app.desk.find_made("tea");
    w.rest();
    let says = |w: &mut World, words: &str| {
        let road = w.app.road(1);
        w.app.desk.hear(&road, nova_model::Down::Bye { words: words.into() });
        w.app.desk.find_misses().into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let name = w.all[1].me.name.clone();
    assert_eq!(says(&mut w, nova_model::COMING), [""; 0]);
    assert_eq!(says(&mut w, nova_model::AWAY), [name]);
}

/// Code is not shown, but what is older than it is.
#[test]
fn behind_a_part_that_is_only_code_it_goes_on() {
    let mut w = World::new(&[(0..210).rev().collect()]);
    for it in &mut w.all[0].made[..200] {
        it.is = Made::File("file:///shop/low.py".into());
    }
    w.app.desk.ask_library();
    w.rest();
    assert!(w.app.desk.library().is_empty() && w.app.desk.library_goes_on());
    assert_eq!(w.whole(), (0..10).rev().collect::<Vec<_>>());
}

/// The next part is empty: with that the other computer's older things can be shown, and the window has to look again.
#[test]
fn an_empty_last_part_lets_the_others_be_seen() {
    let mut w = World::new(&[(1_000..1_200).rev().collect(), (0..5).rev().collect()]);
    w.app.desk.ask_library();
    w.rest();
    assert_eq!(w.times().len(), 200, "between them there could be something");
    let state = w.app.desk.library_state();
    w.older();
    assert_eq!((w.times().len(), w.app.desk.library_from()), (205, None));
    assert_ne!(w.app.desk.library_state(), state);
}

/// A part that was asked for before the list began anew says nothing about the new one.
#[test]
fn a_part_of_the_list_of_before_is_not_put_into_the_new_one() {
    let mut w = World::new(&[(0..450).rev().collect()]);
    w.app.desk.ask_library();
    w.rest();
    let had = w.app.ups.len();
    w.app.desk.ask_older_library();
    w.app.act(&mut w.all);
    // Meanwhile a session came to an end, and so much was made that the list begins anew.
    let (road, mut talk) = (w.app.road(0), w.all[0].things().into_iter().find(Thing::is_thread).unwrap());
    (talk.touched, talk.rev) = (talk.touched + 1_000_000, talk.rev + 1_000);
    w.app.desk.hear(&road, Down::Rows { rev: talk.rev, rows: vec![Row::Thing(talk)], anew: false });
    w.app.desk.ask_library();
    w.app.act(&mut w.all);
    let asked = |older: bool| {
        let is = |up: &Up| match up {
            Up::Get { id, get: Get::Library } if !older => Some(*id),
            Up::Get { id, get: Get::LibraryAfter(..) } if older => Some(*id),
            _ => None,
        };
        w.app.ups[had..].iter().find_map(is).unwrap()
    };
    let (first, older) = (asked(false), asked(true));
    let anew: Vec<_> = (1_000..1_200).rev().map(|at| piece(at, at)).collect();
    for (id, all) in [(first, anew), (older, vec![piece(249, 249)])] {
        w.app.desk.hear(&road, Down::Got { id, got: Ok(Got::Library(all)) });
    }
    assert_eq!(w.times(), (1_000..1_200).rev().collect::<Vec<_>>());
}

#[test]
fn when_a_new_link_took_the_place_of_the_one_that_was_asked_it_is_asked_once_more() {
    let mut w = World::new(&[(0..5).rev().collect()]);
    w.app.desk.ask_library();
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert!(w.app.desk.library_due() && !w.app.desk.knows_library());
    w.app.desk.ask_library();
    w.rest();
    assert_eq!(w.times(), [4, 3, 2, 1, 0]);
}

/// What was asked for the first letters can take longer than what was asked for the whole word.
#[test]
fn a_late_answer_to_earlier_words_does_not_take_the_place_of_the_last_one() {
    let mut w = World::new(&[vec![1]]);
    w.app.desk.find_made("t");
    w.app.desk.find_made("tea");
    let had = w.app.ups.len();
    w.app.act(&mut w.all);
    let asked = |words: &str| {
        let is =
            |up: &Up| if let Up::Get { id, get: Get::Made(it) } = up { (it == words).then_some(*id) } else { None };
        w.app.ups[had..].iter().find_map(is).unwrap()
    };
    let (first, last, road) = (asked("t"), asked("tea"), w.app.road(0));
    for (id, at) in [(last, 7), (first, 8)] {
        w.app.desk.hear(&road, Down::Got { id, got: Ok(Got::Library(vec![piece(at, at)])) });
    }
    assert_eq!(w.app.desk.found_made("tea").iter().map(|it| it.1.at).collect::<Vec<_>>(), [7]);
    assert!(!w.app.desk.find_due());
}

/// What was asked on a link that is gone is asked on the new one: the words of the person, and a small picture.
#[test]
fn a_new_link_is_asked_once_more_for_what_was_looked_for() {
    let mut w = World::new(&[vec![1]]);
    let (thing, item) = (w.all[0].things().into_iter().find(Thing::is_thread).unwrap().id, ItemId::new());
    w.app.desk.find_made("tea");
    w.app.desk.ask_showed(thing, item);
    assert!(!w.app.desk.find_due(), "it is asked");
    w.app.link_anew(&mut w.all, 0);
    w.rest();
    assert!(w.app.desk.find_due());
    let had = w.app.ups.len();
    w.app.desk.find_again();
    w.app.desk.ask_showed(thing, item);
    w.rest();
    let again = &w.app.ups[had..];
    assert!(again.iter().any(|up| matches!(up, Up::Get { get: Get::Made(it), .. } if it == "tea")));
    assert!(again.iter().any(|up| matches!(up, Up::Get { get: Get::Showed { id, .. }, .. } if *id == item)));
    assert!(!w.app.desk.find_due(), "and once is enough");
}

/// What belongs together stays as it was chosen, and a word of a newer Nova is no reason to lose the whole window.
#[test]
fn what_belongs_together_is_kept() {
    use nova_desk::table::MadeIn;
    let mut w = World::new(&[vec![]]);
    assert_eq!(w.app.desk.made_in(), MadeIn::Session);
    w.app.desk.group_made(MadeIn::None);
    assert_eq!(w.app.desk.made_in(), MadeIn::None);
    assert_eq!(serde_json::from_str::<MadeIn>("\"later\"").unwrap(), MadeIn::Session);
    assert_eq!(serde_json::to_string(&MadeIn::Project).unwrap(), "\"project\"");
}
