//! What the window's memory goes to, by owner: kinds, how many and how large, and never a word of a person.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::*;

use crate::sees::World;

const SECRET: &str = "Wednesday-with-Kim ";

fn of(w: &World, what: &str) -> (usize, usize) {
    w.app.desk.weighs().iter().find(|it| it.what == what).map_or((0, 0), |it| (it.many, it.bytes))
}

#[test]
fn each_kind_of_item_says_how_large_it_is() {
    let mut w = World::new(1);
    let t = w.thread(0, SECRET);
    w.rest();
    let before = w.app.desk.weighs();
    assert!(before.iter().map(|it| it.bytes).sum::<usize>() < 100_000, "hardly anything is there: {before:?}");
    let run = Some(RunId(w.all[0].id()));
    let ran = Call { tool: Tool::Run, out: SECRET.repeat(10_000), state: CallState::Done, ..Call::default() };
    let all = [
        Body::Call(ran.clone()),
        Body::Call(ran),
        Body::Words { text: SECRET.repeat(5_000), done: true },
        Body::Thought { text: SECRET.repeat(1_000), took: Some(4) },
    ];
    let items: Vec<_> = all.into_iter().map(|it| w.all[0].item(t, run, it)).collect();
    w.all[0].write(vec![], items);
    w.app.desk.typed(t, &SECRET.repeat(2_000));
    w.rest();
    for (what, many, least) in [
        ("steps in talks", 2, 20_000 * SECRET.len()),
        ("words of agents", 1, 5_000 * SECRET.len()),
        ("thoughts", 1, 1_000 * SECRET.len()),
        ("what is typed", 1, 2_000 * SECRET.len()),
    ] {
        let (had, bytes) = of(&w, what);
        // What stands around it is small beside it. What is typed is there twice: in the box, and as its computer knows it.
        assert!(had >= many && bytes >= least && bytes < 3 * least + 20_000, "{what}: {had}, {bytes} of {least}");
    }
}

#[test]
fn the_largest_stands_first_and_no_word_of_a_person_is_in_it() {
    let mut w = World::new(1);
    let t = w.thread(0, SECRET);
    let run = Some(RunId(w.all[0].id()));
    let words = w.all[0].item(t, run, Body::Words { text: SECRET.repeat(50), done: true });
    w.all[0].write(vec![], vec![words]);
    w.app.desk.typed(t, SECRET);
    w.rest();
    let all = w.app.desk.weighs();
    assert!(all.len() > 2, "{all:?}");
    assert!(all.is_sorted_by(|a, b| a.bytes >= b.bytes), "{all:?}");
    let said = format!("{all:?}");
    for word in ["Wednesday", "Kim", &t.0.to_string()] {
        assert!(!said.contains(word), "{word} is in {said}");
    }
}
