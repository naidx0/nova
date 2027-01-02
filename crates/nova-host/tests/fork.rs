//! Another session begins with all that was said in one, and nothing ties the two together.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_model::*;
use std::time::Duration;

const NONE: Duration = Duration::ZERO;

/// What a person reads there, in its order.
fn read(w: &Window, thing: ThingId) -> Vec<String> {
    let text = |it: &Item| match &it.body {
        Body::Said(it) => Some(it.text.clone()),
        Body::Words { text, .. } => Some(text.clone()),
        Body::Call(it) => Some(format!("> {}", it.target)),
        Body::Note(it) => Some(format!("* {it}")),
        Body::Ask(it) => Some(format!("? {}", it.text)),
        _ => None,
    };
    w.all(thing).filter_map(text).collect()
}

async fn fork(w: &mut Window, from: ThingId) -> ThingId {
    let id = ThingId::new();
    w.ok(Act::Fork { id, from }).await;
    w.look_at(id).await;
    id
}

fn items(w: &Window, thing: ThingId) -> Vec<Item> {
    w.all(thing).cloned().collect()
}

#[tokio::test]
async fn it_has_all_that_was_said_and_the_first_one_hears_nothing_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "The number is 4711").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.words(&key, "I keep that.").await;
    p.tell(Event::Spent(Spent { input: Some(7), output: Some(3), ..Spent::default() })).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    w.ok(Act::Rename { id: thing, name: "Shop".into() }).await;
    w.wait(100).await;
    let (row, was) = (w.thing(thing).clone(), items(&w, thing));

    let new = fork(&mut w, thing).await;
    assert_eq!(read(&w, new), ["The number is 4711", "I keep that.", "* Forked from Shop"]);
    assert_eq!(w.ends(new), [Why::Done]);
    let it = w.thing(new).clone();
    assert_eq!((&*it.name, it.mark, it.from, &it.kind), ("Fork of Shop", Mark::Idle, None, &row.kind));
    assert_eq!(it.workspace, row.workspace);
    assert_eq!(it.forked.map(|it| (it.from, it.n, it.fresh)), Some((thing, 4, true)));
    let spent = |it: &Item| matches!(&it.body, Body::Ended(it) if it.spent.is_some());
    assert!(was.iter().any(spent) && !w.all(new).any(spent), "what was used counts once");
    let ids: Vec<_> = was.iter().map(|it| it.id).collect();
    assert!(w.all(new).all(|it| !ids.contains(&it.id) && it.thing == new));

    w.wait(200).await;
    assert_eq!((w.thing(thing), items(&w, thing)), (&row, was), "the first one is as it was");
    let told = std::iter::from_fn(|| p.told.try_recv().ok()).find(|it| !matches!(it, Tell::Name(_)));
    assert!(programs.none() && told.is_none(), "nobody was told or started anything");

    // It is called by what is said in it, and not by what was said in the first one.
    w.say(new, "Build the cart").await;
    w.until("its name", |w| w.thing(new).name == "Build the cart").await;
    assert!(w.thing(new).forked.as_ref().is_some_and(|it| !it.fresh));
    assert_eq!(w.thing(thing).name, "Shop");

    // And each goes without the other.
    w.ok(Act::Delete { id: thing }).await;
    w.wait(100).await;
    assert_eq!(read(&w, new)[..3], ["The number is 4711", "I keep that.", "* Forked from Shop"]);
}

/// Nobody waits for the first one, and it does not wait for anybody: its message that waits and its question stay with it.
#[tokio::test]
async fn while_it_works_each_fork_has_all_up_to_its_last_finished_turn() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.ok(Act::Rename { id: thing, name: "Shop".into() }).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    p.answer("One.").await;
    w.ended(thing, 1).await;
    w.say(thing, "second").await;
    let key = p.begin().await;
    p.words(&key, "Half of").await;
    w.say(thing, "third").await;
    w.until("half of it", |w| w.words(thing).len() == 2).await;
    let line = "* Forked from Shop. It was at work, so this has everything up to its last finished answer.";
    for _ in 0..3 {
        let new = fork(&mut w, thing).await;
        assert_eq!(read(&w, new), ["first", "One.", line]);
        assert!(!w.busy(new) && w.thing(new).waiting.is_empty());
    }
    assert!(programs.none() && w.busy(thing), "it was neither stopped nor told anything");
    p.words(&key, " two.").await;
    p.end(key, Why::Done).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("what waited is not said") };
    assert_eq!(text, "third");
    p.tell(Event::Began(Some(key.clone()))).await;
    // It waited there when that turn ended, so it stands before its end.
    let new = fork(&mut w, thing).await;
    assert_eq!(read(&w, new), ["first", "One.", "second", "Half of two.", line]);
    assert!(w.all(new).map(|it| it.n).eq(1..=7), "and nothing is missing between them");
    p.end(key, Why::Done).await;
    w.ended(thing, 3).await;
    assert!(w.words(thing).contains(&"Half of two."));
}

#[tokio::test]
async fn there_is_none_of_what_has_no_answer_yet() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let id = ThingId::new();
    assert_eq!(w.no(Act::Fork { id, from: thing }).await, NoCode::Late, "nothing was said");
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    assert_eq!(w.no(Act::Fork { id, from: thing }).await, NoCode::Late, "nothing was answered");
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    assert_eq!(w.no(Act::Fork { id: thing, from: thing }).await, NoCode::Clash);
    assert_eq!(w.no(Act::Fork { id, from: ThingId::new() }).await, NoCode::Missing);
    w.ok(Act::Fork { id, from: thing }).await;
    assert_eq!(w.no(Act::Fork { id, from: thing }).await, NoCode::Clash);
}
