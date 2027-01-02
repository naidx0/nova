//! A helper stands in line because its computer is full, and a person has it begin on another one that has room.

use super::{goes_on::quiet, *};
use nova_host::load::Room;
use nova_model::{Fares, health::Load};

/// Whether each of the two has memory for one more. Until a test says no they have.
static FULL: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

fn fits<const WHICH: usize>(room: &mut Room, beside: usize) -> Option<usize> {
    let used = if FULL[WHICH].load(SeqCst) { 14.8 } else { 2.0 };
    Some(room.fits_in(Load { busy: 0.0, cores: 16, used, all: 16.0, net: [0.0; 2], disk: None }, beside))
}

pub fn here(room: &mut Room, beside: usize) -> Option<usize> {
    fits::<0>(room, beside)
}

pub fn there(room: &mut Room, beside: usize) -> Option<usize> {
    fits::<1>(room, beside)
}

/// Two are at work on this computer and these two wait for memory.
async fn two_wait(it: &Two, near: &mut Seat) -> [ThingId; 2] {
    FULL[0].store(true, SeqCst);
    near.open(it.boss);
    let mut all = vec![];
    for (name, words) in [("One", "wait"), ("Two", "wait"), ("Prices", "say The price is 7 euros"), ("Last", "wait")] {
        asks(near, it.boss, &tool("start", json!({"name": name, "words": words}))).await;
        all.push(helper(near, it.boss, name).await.id);
    }
    until_row(near, all[2], "it waits", |it| it.line == "Waiting for free memory").await;
    until_row(near, all[3], "it waits behind it", |it| it.line == "Waiting for free memory, 1 ahead").await;
    [all[2], all[3]]
}

/// Where each could begin, and why not.
async fn places(near: &mut Seat, of: ThingId) -> Vec<(String, Option<String>)> {
    goes_on::places(near, of).await.into_iter().map(|it| (it.name, it.why)).collect()
}

/// The press that has another one begin at Desk in the place of this one, and who that will be.
async fn at_desk(near: &mut Seat, old: ThingId) -> (Act, ThingId) {
    let (new, on) = (ThingId::new(), goes_on::place(&goes_on::places(near, old).await, "Desk"));
    (Act::StartNow { thing: old, at: Some(StartAt { new, on }) }, new)
}

/// It begins there with its order and nothing else, and nobody does that here. The one behind it moves up.
#[tokio::test]
async fn one_that_waits_begins_on_a_computer_with_room() {
    let (it, mut near, mut far) = Two::new().await;
    let [old, last] = two_wait(&it, &mut near).await;
    assert_eq!(places(&mut near, old).await, [("Laptop".into(), Some("busy too".into())), ("Desk".into(), None)]);
    let (act, new) = at_desk(&mut near, old).await;
    near.does(act).await;
    let row = until_row(&mut near, old, "it stepped aside", |it| !it.busy()).await;
    assert_eq!((row.stands(0), row.relay.to, row.waits, row.lacks), (Fares::Aside, Some(new), false, None), "{row:?}");
    until_row(&mut far, new, "it is there", |_| true).await;
    let row = until_row(&mut near, new, "it is done there", |it| !it.busy()).await;
    assert_eq!((&*row.on.unwrap().host.name, row.from, row.relay.from), ("Desk", Some(it.boss), Some(old)));
    until_row(&mut near, last, "it moved up", |it| it.line == "Waiting for free memory").await;
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    FULL[0].store(false, SeqCst);
    until_row(&mut near, last, "it works", |it| !it.waits).await;
    quiet(&mut near).await;
    let all = came(&near, it.boss);
    assert!(all.len() == 1 && all[0].contains("The price is 7 euros"), "{all:?}");
    assert!(
        !it.told(0).lines().any(|it| it.trim_start().starts_with("say The price")),
        "it never began here: {}",
        it.told(0)
    );
    let told = it.told(1);
    assert_eq!(told.matches("say The price is 7 euros").count(), 1, "{told}");
    for not in ["Another helper had this task", "Nobody wrote down", "was stopped"] {
        assert!(!told.contains(not), "nothing was begun, so there is nothing to look for: {told}");
    }
}

/// It got a place in the moment of the press. It works on, and no second one begins.
#[tokio::test]
async fn one_that_has_just_begun_is_not_taken_away() {
    let (it, mut near, mut far) = Two::new().await;
    let [old, _] = two_wait(&it, &mut near).await;
    let (act, _) = at_desk(&mut near, old).await;
    near.does(Act::StartNow { thing: old, at: None }).await;
    let no = near.act(act).await;
    assert!(matches!(&no, Outcome::No(no) if no.words == "It just started here."), "{no:?}");
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    assert!(came(&near, it.boss)[0].contains("The price is 7 euros"));
    assert_eq!(helpers(&near, it.boss).len(), 4);
    quiet(&mut far).await;
    assert!(it.told(1).is_empty(), "{}", it.told(1));
}

/// What it was told while it stood in line goes along.
#[tokio::test]
async fn what_it_was_told_in_line_goes_along() {
    let (it, mut near, _far) = Two::new().await;
    let [old, _] = two_wait(&it, &mut near).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": old.0, "words": "Look at the ferry too"}))).await;
    let mut look = it.seat(0).await;
    look.open(old);
    until(&mut look, "it is told", |s| {
        s.items()
            .iter()
            .any(|it| matches!(&it.body, Body::Said(it) if it.text.contains("the ferry") && it.sent == Sent::Waiting))
    })
    .await;
    let (act, _) = at_desk(&mut near, old).await;
    near.does(act).await;
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    let told = it.told(1);
    assert!(told.contains("say The price is 7 euros") && told.contains("Look at the ferry too"), "{told}");
    assert!(!told.contains("Another helper had this task"), "{told}");
}

/// Before the press it is known where it cannot begin. It never touched a file, and its order may be about them all the same.
#[tokio::test]
async fn it_is_said_before_the_press_where_one_that_waits_cannot_begin() {
    let (it, mut near, mut far) = Two::new().await;
    let [old, _] = two_wait(&it, &mut near).await;
    let desk = |all: Vec<(String, Option<String>)>| all.into_iter().find(|it| it.0 == "Desk").unwrap().1;
    assert_eq!(desk(places(&mut near, old).await), None);
    FULL[1].store(true, SeqCst);
    assert_eq!(desk(places(&mut near, old).await), None, "two always work, and nobody does there");
    for name in ["There", "Beside it"] {
        asks(&mut near, it.boss, &starts(name, "wait")).await;
        let id = helper(&mut far, it.boss, name).await.id;
        until_row(&mut far, id, "it works", |it| it.busy() && !it.waits).await;
    }
    assert_eq!(desk(places(&mut near, old).await).as_deref(), Some("busy too"));
    FULL[1].store(false, SeqCst);
    assert_eq!(desk(places(&mut near, old).await), None);
    git(&it.shop(1), &["remote", "set-url", "origin", "https://example.com/acme/other.git"]);
    assert_eq!(desk(places(&mut near, old).await).as_deref(), Some("does not have this project"));
}

/// The one that waits does so on the other computer. The press here goes there.
#[tokio::test]
async fn one_that_waits_elsewhere_starts_there_now() {
    let (it, mut near, mut far) = Two::new().await;
    FULL[1].store(true, SeqCst);
    near.open(it.boss);
    let mut all = vec![];
    for (name, words) in [("One", "wait"), ("Two", "wait"), ("Prices", "say The price is 7 euros")] {
        asks(&mut near, it.boss, &starts(name, words)).await;
        all.push(helper(&mut far, it.boss, name).await.id);
    }
    let row = until_row(&mut near, all[2], "it waits there", |it| it.line == "Waiting for free memory").await;
    assert_eq!((row.waits, row.lacks), (true, Some(Lacks::Memory)));
    near.does(Act::StartNow { thing: all[2], at: None }).await;
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    assert!(came(&near, it.boss)[0].contains("The price is 7 euros"));
}
