//! A helper is stopped, or its computer goes away, and another one goes on with its work: with what is missing, on this
//! computer or on another.

use super::*;
use nova_model::Fares;

/// Six parts, each with what came of it. It holds after the fourth, and what it does then comes too late.
pub fn six() -> String {
    let names = ["One", "Two", "Three", "Four", "Five", "Six"];
    let plan = |done: usize| {
        let all = names.iter().enumerate().map(|(i, it)| format!("{}{it}", if i < done { "+" } else { "" }));
        format!("plan {}", all.collect::<Vec<_>>().join(", "))
    };
    let mut lines = vec![];
    for (i, name) in names.iter().enumerate() {
        if i == 4 {
            lines.push("hold".into());
        }
        lines.push(format!("say {name} costs {} euros", i + 1));
        lines.push(plan(i + 1));
    }
    lines.push(tool("say", json!({"to": "Boss", "words": "say Too late"})));
    lines.push("say All six are there".into());
    lines.join("\n")
}

/// The computer of whoever is stopped lets it go on from its fourth part.
pub fn lets_go(it: &Two, which: usize) {
    std::fs::write(it.folders[which].path().join("go"), "").unwrap();
}

/// A helper on the second computer that has four of six parts, and that computer is away.
pub async fn four_of_six(it: &Two, near: &mut Seat, far: &mut Seat) -> ThingId {
    near.open(it.boss);
    asks(near, it.boss, &starts("Prices", &six())).await;
    let old = helper(far, it.boss, "Prices").await.id;
    let mut look = it.seat(0).await;
    look.open(old);
    look.until_said("Four costs 4 euros").await;
    until(&mut look, "four are done", |s| {
        s.items().iter().any(|it| {
            matches!(&it.body, Body::Plan(plan) if plan.phases[0].steps.iter().filter(|it| it.state == StepState::Done).count() == 4)
        })
    })
    .await;
    it.wire.cut();
    until_row(near, old, "its computer is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    old
}

/// All that somebody who sits here can see of this one.
async fn stands(it: &Two, id: ThingId) -> (Thing, Vec<Item>) {
    let mut look = it.seat(0).await;
    look.open(id);
    let row = until_row(&mut look, id, "it is there", |_| true).await;
    until(&mut look, "its talk", |s| s.items().iter().any(|it| it.thing == id)).await;
    (row, look.items().into_iter().filter(|it| it.thing == id).collect())
}

/// Six parts, stopped after four, and its computer is gone. The next one does two, and there are six, none of them twice.
/// The late answer of the first one changes nothing and wakes nobody.
#[tokio::test]
async fn the_next_one_does_what_is_missing_and_a_late_answer_changes_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    let old = four_of_six(&it, &mut near, &mut far).await;
    near.does(Act::Stop { thing: old }).await;
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    let row = until_row(&mut near, new, "it is done here", |it| !it.busy() && !it.line.is_empty()).await;
    assert!(row.on.is_none() && row.from == Some(it.boss) && row.name.starts_with("Prices"), "{row:?}");
    let batch = stands(&it, old).await.0.batch;
    assert!(batch.is_some() && row.batch == batch, "it does what that one was started for: {batch:?}, {:?}", row.batch);
    until(&mut near, "what came of it", |s| came(s, it.boss).iter().any(|it| it.contains("Six"))).await;
    let told = it.told(0);
    let order = told.split("Another helper had this task before you").nth(1).expect(&told);
    assert!(
        order.contains("One costs 1 euros") && order.contains("Four costs 4 euros") && !order.contains("Five costs"),
        "what is there it is told: {order}"
    );
    let last = came(&near, it.boss).pop().unwrap();
    for (i, name) in ["One", "Two", "Three", "Four"].iter().enumerate() {
        assert_eq!(last.matches(&format!("{name} costs {} euros", i + 1)).count(), 1, "{last}");
    }
    assert!(["Five", "Six"].iter().all(|it| last.contains(it)) && !last.contains("Five costs"), "{last}");

    // It goes on where nobody hears it, to its end.
    let (row, items) = stands(&it, old).await;
    assert_eq!(row.stands(0), Fares::Aside, "{row:?}");
    lets_go(&it, 1);
    far.open(old);
    far.until_said("All six are there").await;
    until_row(&mut far, old, "it rests there", |it| !it.busy()).await;
    quiet(&mut near).await;
    let boss = near.talk().len();
    it.wire.mend();
    until_row(&mut far, old, "it is away there, too", |it| it.settled).await;
    quiet(&mut near).await;
    assert_eq!(near.talk().len(), boss, "nobody wakes: {:?}", near.talk());
    assert!(!rows(&near)[&it.boss].busy());
    let (after, talk) = stands(&it, old).await;
    assert_eq!((after.stands(0), &after.line, talk), (Fares::Aside, &row.line, items));
}

/// Where the work of this one can go on, as the window hears it.
pub async fn places(near: &mut Seat, of: ThingId) -> Vec<Place> {
    let id = near.heard.len() as u64 + 1_000;
    near.up(&Up::Get { id, get: Get::Places(of) });
    loop {
        match near.hear().await.unwrap() {
            Down::Got { id: is, got: Ok(Got::Places(it)) } if is == id => return it,
            Down::Got { id: is, got } if is == id => panic!("{got:?}"),
            _ => {}
        }
    }
}

pub fn place(all: &[Place], name: &str) -> HostId {
    all.iter().find(|it| it.name == name).unwrap_or_else(|| panic!("{name} is not in {all:?}")).host
}

/// How often each part stands in what its session hears.
pub fn count(text: &str, words: &str) -> usize {
    text.matches(words).count()
}

pub async fn quiet(seat: &mut Seat) {
    let more = async { while seat.hear().await.is_ok() {} };
    let _ = timeout(Duration::from_millis(1_200), more).await;
}

/// It works here and goes on there. The one that was stopped has its end, and its words into the talk of its session do not
/// come any more.
#[tokio::test]
async fn one_that_works_here_goes_on_at_another_computer() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("start", json!({"name": "Prices", "words": six()}))).await;
    let old = helper(&mut near, it.boss, "Prices").await.id;
    near.open(old);
    until(&mut near, "four are done", |s| answers(s).contains("Four costs")).await;
    let all = places(&mut near, old).await;
    assert_eq!(all.iter().map(|it| (&*it.name, &it.why)).collect::<Vec<_>>(), [("Laptop", &None), ("Desk", &None)]);
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: Some(place(&all, "Desk")) }).await;
    lets_go(&it, 0);
    let row = until_row(&mut near, old, "it has ended", |it| !it.busy()).await;
    assert_eq!((row.stands(0), row.relay.to, row.settled), (Fares::Aside, Some(new), true), "{row:?}");
    let batch = row.batch;
    let there = until_row(&mut far, new, "it is there", |_| true).await;
    let row = until_row(&mut near, new, "it is done there", |it| it.relay.done == 6 && !it.busy()).await;
    assert!(batch.is_some() && [there.batch, row.batch] == [batch; 2], "it does what that one was started for");
    assert_eq!((&*row.on.unwrap().host.name, row.relay.of, row.relay.from), ("Desk", 6, Some(old)));
    near.open(it.boss);
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    quiet(&mut near).await;
    let all = came(&near, it.boss);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!((1..=4).all(|n| count(&all[0], &format!("costs {n} euros")) == 1) && all[0].contains("Six"), "{}", all[0]);
    assert!(!near.talk().iter().any(|it| it.0 == Some(Who::Agent(old))), "{:?}", near.talk());
}

/// It did not answer yet, and nobody knows whether it is away. Nobody says that it is, or that its Nova is an old one.
#[tokio::test]
async fn a_computer_that_did_not_answer_yet_is_neither_away_nor_old() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Prices", &six())).await;
    let old = helper(&mut far, it.boss, "Prices").await.id;
    until_row(&mut near, old, "it works", |it| it.busy() && !it.line.starts_with("On its way")).await;
    it.wire.unsure.store(true, SeqCst);
    it.wire.cut();
    let all = places(&mut near, old).await;
    assert_eq!(
        all.iter().map(|it| (&*it.name, it.why.as_deref())).collect::<Vec<_>>(),
        [("Laptop", None), ("Desk", Some("not reached yet"))]
    );
}

/// Two windows, two computers, one moment: the first counts, and the second one is told where it goes on.
#[tokio::test]
async fn two_presses_in_one_moment_make_one() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Prices", &six())).await;
    let old = helper(&mut far, it.boss, "Prices").await.id;
    until_row(&mut near, old, "it works", |it| it.busy() && !it.line.starts_with("On its way")).await;
    let desk = place(&places(&mut near, old).await, "Desk");
    let mut other = it.seat(0).await;
    let (one, two) = (ThingId::new(), ThingId::new());
    let (a, b) = tokio::join!(
        near.act(Act::GoOn { thing: old, new: one, on: None }),
        other.act(Act::GoOn { thing: old, new: two, on: Some(desk) })
    );
    let why = |it: &Outcome| if let Outcome::No(no) = it { Some((no.code, no.words.clone())) } else { None };
    let refused: Vec<_> = [&a, &b].into_iter().filter_map(why).collect();
    let [(NoCode::Clash, words)] = &refused[..] else { panic!("{a:?} {b:?}") };
    let (is, at) = if a == Outcome::Ok { (one, "") } else { (two, " on Desk") };
    assert_eq!(*words, format!("\"Prices 2\" goes on with this{at}."));
    let row = until_row(&mut other, old, "it leads there", |it| it.relay.to.is_some()).await;
    assert_eq!(row.relay.to, Some(is));
    assert_eq!(helpers(&other, it.boss).len(), 2);
}

/// The same press comes twice, and the engine ends right behind it. One goes on, and it is told once.
#[tokio::test]
async fn a_press_is_done_once_also_when_nova_begins_anew() {
    let (mut it, mut near, mut far) = Two::new().await;
    let old = four_of_six(&it, &mut near, &mut far).await;
    let (id, new) = (ActId::new(), ThingId::new());
    let act = || Up::Do(Do { id, act: Act::GoOn { thing: old, new, on: None } });
    near.up(&act());
    near.up(&act());
    until_row(&mut near, old, "it is kept", |it| it.relay.to == Some(new)).await;
    it.ends(0);
    it.starts(0);
    let mut near = it.seat(0).await;
    near.open(it.boss);
    near.up(&act());
    until(&mut near, "it is known", |s| s.heard.iter().any(|it| matches!(it, Down::Done { outcome: Outcome::Ok, .. })))
        .await;
    until_row(&mut near, new, "it is over", |it| !it.busy()).await;
    quiet(&mut near).await;
    assert_eq!(helpers(&near, it.boss).len(), 2);
    let rows = rows(&near);
    assert_eq!((rows[&old].relay.to, rows[&old].stands(0)), (Some(new), Fares::Aside));
}

/// A third one goes on with what the second one left, and its session hears of each part once.
#[tokio::test]
async fn a_third_one_has_the_parts_of_both_before_it() {
    let (it, mut near, mut far) = Two::new().await;
    std::fs::write(it.folders[0].path().join("goes-on"), "say Five costs 5 euros\nplan +Five, Six\nwait").unwrap();
    let old = four_of_six(&it, &mut near, &mut far).await;
    let (second, third) = (ThingId::new(), ThingId::new());
    near.does(Act::GoOn { thing: old, new: second, on: None }).await;
    let row = until_row(&mut near, second, "five are done", |it| it.relay.done == 5).await;
    assert_eq!((row.relay.of, &*row.relay.next), (6, "Six"));
    std::fs::remove_file(it.folders[0].path().join("goes-on")).unwrap();
    near.does(Act::GoOn { thing: second, new: third, on: None }).await;
    let row = until_row(&mut near, third, "all are done", |it| !it.busy() && it.relay.done == 6).await;
    assert_eq!((&*row.name, row.relay.of), ("Prices 3", 6));
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    quiet(&mut near).await;
    let all = came(&near, it.boss);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!((1..=5).all(|n| count(&all[0], &format!("costs {n} euros")) == 1), "{}", all[0]);
    assert_eq!(count(&all[0], "Six is there"), 0, "it says that itself: {}", all[0]);
    assert!(all[0].contains("Now there is all: Six"), "{}", all[0]);
}

/// Nobody wrote down what is finished, so the next one is told that, and reads the talk.
#[tokio::test]
async fn without_a_list_the_next_one_is_told_to_look_first() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Letter", "say The letter is written\nwait")).await;
    let old = helper(&mut far, it.boss, "Letter").await.id;
    near.open(old);
    near.until_said("The letter is written").await;
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    let row = until_row(&mut near, new, "it is done", |it| !it.busy()).await;
    assert_eq!((row.relay.done, row.relay.of), (0, 0));
    let told = it.told(0);
    let order = told.split("Another helper had this task before you").nth(1).expect(&told);
    assert!(
        order.contains("Nobody wrote down what of it is finished") && order.contains("cannot be taken back"),
        "{order}"
    );
    assert!(order.contains("Agent: The letter is written"), "{order}");
}

/// What was only called done is missing, and is told as that.
#[tokio::test]
async fn a_part_with_nothing_to_show_for_it_is_missing() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let words = "read a.txt\nplan +One, Two, Three\nread b.txt\nsay Two is blue\nplan +One, +Two, Three\nwait";
    asks(&mut near, it.boss, &starts("Look", words)).await;
    let old = helper(&mut far, it.boss, "Look").await.id;
    near.open(old);
    until(&mut near, "two are done", |s| {
        s.items().iter().any(|it| matches!(&it.body, Body::Plan(it) if it.phases[0].steps[1].state == StepState::Done))
    })
    .await;
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    until_row(&mut near, new, "it is done", |it| !it.busy() && it.relay.done == 3).await;
    let told = it.told(0);
    assert!(told.contains("- One (it called this done, and nobody knows what came of it"), "{told}");
    assert!(told.contains("- Two: Two is blue") && told.contains("- Three"), "{told}");
}

/// Whoever speaks to the one that was stopped hears who goes on. It never comes back to life.
#[tokio::test]
async fn the_one_that_was_stopped_hears_nobody_any_more() {
    let (it, mut near, mut far) = Two::new().await;
    let old = four_of_six(&it, &mut near, &mut far).await;
    near.does(Act::GoOn { thing: old, new: ThingId::new(), on: None }).await;
    let no = near.says(old, "say Still there?").await;
    assert!(matches!(&no, Outcome::No(no) if no.words == "\"Prices 2\" goes on with this."), "{no:?}");
    asks(&mut near, it.boss, &tool("say", json!({"to": old.0, "words": "say Again"}))).await;
    until(&mut near, "a no", |s| answers(s).contains("goes on with this")).await;
    it.wire.mend();
    until_row(&mut far, old, "stopped there", |it| !it.busy() && it.settled).await;
    // Brought back into the list it still does nothing.
    near.does(Act::Settle { id: old, settled: false, at: None }).await;
    lets_go(&it, 1);
    quiet(&mut near).await;
    assert!(!it.told(1).contains("Still there?") && !it.told(1).contains("say Again"));
    let mut look = it.seat(1).await;
    look.open(old);
    look.until_said("Four costs 4 euros").await;
    quiet(&mut look).await;
    assert!(!answers(&look).contains("Five costs"), "{}", answers(&look));
}

/// The one it should go on at is away. The next one says so, and from there it goes on with all that was finished.
#[tokio::test]
async fn a_computer_that_is_away_is_said_and_nothing_is_lost() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("start", json!({"name": "Prices", "words": six()}))).await;
    let old = helper(&mut near, it.boss, "Prices").await.id;
    near.open(old);
    until(&mut near, "four are done", |s| answers(s).contains("Four costs")).await;
    let desk = place(&places(&mut near, old).await, "Desk");
    it.wire.cut();
    let all = places(&mut near, old).await;
    assert_eq!(all[1], Place { host: desk, name: "Desk".into(), why: Some("away".into()) });
    let (second, third) = (ThingId::new(), ThingId::new());
    near.does(Act::GoOn { thing: old, new: second, on: Some(desk) }).await;
    let row = until_row(&mut near, second, "it says why", |it| !it.busy()).await;
    assert_eq!(row.line, "It did not begin on Desk: Desk is away.");
    assert_eq!((row.relay.done, row.relay.of), (4, 6));
    near.does(Act::GoOn { thing: second, new: third, on: None }).await;
    until_row(&mut near, third, "all are done", |it| !it.busy() && it.relay.done == 6).await;
    it.wire.mend();
    quiet(&mut near).await;
    assert!(it.told(1).is_empty(), "nothing begins there later: {}", it.told(1));
}

/// Stopped while Nova still looks at that computer, it never begins there.
#[tokio::test]
async fn a_stop_before_it_begins_there_holds() {
    let (it, mut near, _far) = Two::new().await;
    asks(&mut near, it.boss, &tool("start", json!({"name": "Prices", "words": "say One\nwait"}))).await;
    let old = helper(&mut near, it.boss, "Prices").await.id;
    until_row(&mut near, old, "it works", |it| it.busy()).await;
    let desk = place(&places(&mut near, old).await, "Desk");
    it.wire.cut();
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: Some(desk) }).await;
    near.does(Act::Stop { thing: new }).await;
    let row = until_row(&mut near, new, "it is stopped", |it| !it.busy()).await;
    assert_eq!(row.line, STOPPED);
    it.wire.mend();
    quiet(&mut near).await;
    assert!(it.told(1).is_empty(), "{}", it.told(1));
}

/// The line broke right after it began, before anything of its talk was here. Whoever goes on has the order all the same.
#[tokio::test]
async fn one_whose_talk_never_came_goes_on_here_with_its_order() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Prices", "say One costs 1 euro")).await;
    let old = helper(&mut near, it.boss, "Prices").await.id;
    it.wire.cut();
    until_row(&mut near, old, "it is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    does(&it, "say All of it is there");
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    until_row(&mut near, new, "it is done here", |it| !it.busy() && it.line.contains("All of it")).await;
    assert!(it.told(0).contains("say One costs 1 euro"), "{}", it.told(0));
    let was = near.thing(old);
    assert_eq!((&*was.line, was.busy()), (STOPPED, false), "the one before is not at work beside it");
}

/// The step of a plan goes along with its helper, and the plan hears what came of all of it.
#[tokio::test]
async fn a_step_of_a_plan_goes_on_with_the_next_one() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let first = "say One is green\nplan +One, Two\nhold";
    let steps = json!([
        {"words": first, "helper": true, "computer": "Desk"},
        {"words": "say Then this", "helper": true, "computer": "Desk"},
    ]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some_and(|it| it.steps.len() == 2)).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    until(&mut near, "it works", |s| plan(s).unwrap().steps[0].thing.is_some()).await;
    let old = plan(&near).unwrap().steps[0].thing.unwrap();
    until_row(&mut far, old, "it is there", |it| it.busy()).await;
    let mut look = it.seat(0).await;
    look.open(old);
    look.until_said("One is green").await;
    until(&mut look, "its list", |s| s.items().iter().any(|it| matches!(it.body, Body::Plan(_)))).await;
    it.wire.cut();
    until_row(&mut near, old, "it is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    until(&mut near, "both steps are done", |s| plan(s).unwrap().steps.iter().all(|it| it.state == plans::State::Done))
        .await;
    let it_is = plan(&near).unwrap();
    assert!(it_is.steps[0].thing == Some(new) && it_is.steps.iter().all(|it| it.on.is_none()), "{it_is:?}");
    let told = it.told(0);
    let next = told.split("This is step 2 ").nth(1).expect(&told);
    assert!(next.contains("One is green") && next.contains("Two"), "the next step gets all of it: {next}");
}

const ONLY_READS: &str = "Others work in this project and you have no copy of it, so change nothing in it.";

/// What this file of the project on the first computer has in it.
fn lies(it: &Two, file: &str) -> String {
    std::fs::read_to_string(it.shop(0).join(file)).unwrap_or_default()
}

/// What the next one does, whatever is missing.
fn does(it: &Two, script: &str) {
    std::fs::write(it.folders[0].path().join("goes-on"), script).unwrap();
}

/// A second helper of the same session, that writes in the project on this computer and is still at it.
async fn writes_here(it: &Two, near: &mut Seat) -> ThingId {
    asks(near, it.boss, &tool("start", json!({"name": "Till", "words": "edit till.txt two\nsay Two is in it\nwait"})))
        .await;
    let till = helper(near, it.boss, "Till").await.id;
    let mut look = it.seat(0).await;
    look.open(till);
    look.until_said("Two is in it").await;
    till
}

/// Two never write into one folder. The one that goes on comes from another computer, and here somebody writes in the project
/// already: it has a copy of its own, with all that lies there now.
#[tokio::test]
async fn one_that_goes_on_beside_another_one_that_writes_has_a_copy_of_its_own() {
    let (it, mut near, mut far) = Two::new().await;
    let old = four_of_six(&it, &mut near, &mut far).await;
    writes_here(&it, &mut near).await;
    does(&it, "edit till.txt two => three\nsay All of it is there");
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    let row = until_row(&mut near, new, "it is done here", |it| !it.busy() && it.line.contains("All of it")).await;
    assert_eq!(lies(&it, "till.txt"), "two", "nobody wrote over what the other one wrote");
    let copy = row.copy.expect("a copy of its own");
    assert_eq!(std::fs::read_to_string(Path::new(&copy.folder).join("till.txt")).unwrap(), "three");
    assert!(!it.told(0).contains(ONLY_READS), "{}", it.told(0));
}

/// Of this project there can be no copy. It is told that it only reads, and so is the person.
#[tokio::test]
async fn where_there_can_be_no_copy_it_only_reads_beside_another_one_that_writes() {
    let (it, mut near, mut far) = Two::new().await;
    let old = four_of_six(&it, &mut near, &mut far).await;
    std::fs::remove_dir_all(it.shop(0).join(".git")).unwrap();
    writes_here(&it, &mut near).await;
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    let row = until_row(&mut near, new, "it is done here", |it| !it.busy() && !it.line.is_empty()).await;
    assert!(row.copy.is_none(), "{row:?}");
    assert_eq!(count(&it.told(0), ONLY_READS), 1, "{}", it.told(0));
    let says = |s: &Seat| s.items().iter().any(|it| matches!(&it.body, Body::Note(it) if it.contains("It only reads")));
    until(&mut near, "it is said", says).await;
}

/// One that wrote here gives its place to the one that goes on for it, and the others beside it only read. So that one writes
/// there as well, and sees what was begun.
#[tokio::test]
async fn one_that_takes_the_place_of_another_one_writes_where_that_one_wrote() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    let old = writes_here(&it, &mut near).await;
    asks(&mut near, it.boss, &tool("start", json!({"name": "Looks", "words": "wait"}))).await;
    until(&mut near, "that one only reads", |s| answers(s).contains("It only reads")).await;
    does(&it, "edit till.txt two => three\nsay All of it is there");
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    let row = until_row(&mut near, new, "it is done here", |it| !it.busy() && it.line.contains("All of it")).await;
    assert!(row.copy.is_none(), "{row:?}");
    assert_eq!(lies(&it, "till.txt"), "three");
    assert_eq!(count(&it.told(0), ONLY_READS), 1, "the other one: {}", it.told(0));
}

/// The step of a plan that goes on beside another one has a copy, too, and is done when what it changed is in the project.
#[tokio::test]
async fn a_step_that_goes_on_beside_another_one_brings_what_it_changed() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let steps = json!([
        {"words": "say One is green\nplan +One, Two\nhold", "helper": true, "needs": [], "computer": "Desk"},
        {"words": "edit till.txt two\nsay Two is in it\nwait", "helper": true, "needs": []},
    ]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some_and(|it| it.steps.len() == 2)).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    until(&mut near, "both work", |s| plan(s).unwrap().steps.iter().all(|it| it.thing.is_some())).await;
    let [old, other] = [0, 1].map(|n| plan(&near).unwrap().steps[n].thing.unwrap());
    until_row(&mut far, old, "it is there", |it| it.busy()).await;
    let mut look = it.seat(0).await;
    look.open(other);
    look.until_said("Two is in it").await;
    it.wire.cut();
    until_row(&mut near, old, "it is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    does(&it, "edit new.txt here\nsay All of it is there");
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    until(&mut near, "the step is done", |s| plan(s).unwrap().steps[0].state == plans::State::Done).await;
    assert!(rows(&near)[&new].copy.is_some(), "{:?}", rows(&near)[&new]);
    assert_eq!((&*lies(&it, "new.txt"), &*lies(&it, "till.txt")), ("here", "two"));
    assert!(plan(&near).unwrap().steps[1].at_work(), "{:?}", plan(&near));
}

/// It got its copy here, and then it goes on at the other computer again. There is no copy, so it can be begun again there.
#[tokio::test]
async fn a_step_that_had_a_copy_here_and_goes_back_can_be_begun_again() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let steps = json!([
        {"words": "say One is green\nplan +One, Two\nhold", "helper": true, "needs": [], "computer": "Desk"},
        {"words": "edit till.txt two\nsay Two is in it\nwait", "helper": true, "needs": []},
    ]);
    asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
    until(&mut near, "the plan", |s| plan(s).is_some_and(|it| it.steps.len() == 2)).await;
    until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
    near.does(Act::Plan(plan(&near).unwrap().start())).await;
    until(&mut near, "both work", |s| plan(s).unwrap().steps.iter().all(|it| it.thing.is_some())).await;
    let [old, other] = [0, 1].map(|n| plan(&near).unwrap().steps[n].thing.unwrap());
    until_row(&mut far, old, "it is there", |it| it.busy()).await;
    let mut look = it.seat(0).await;
    look.open(other);
    look.until_said("Two is in it").await;
    let desk = place(&places(&mut near, old).await, "Desk");
    it.wire.cut();
    until_row(&mut near, old, "it is away", |it| it.on.as_ref().unwrap().away.is_some()).await;
    does(&it, "say Three is here\nwait");
    let here = ThingId::new();
    near.does(Act::GoOn { thing: old, new: here, on: None }).await;
    until_row(&mut near, here, "it works here", |it| it.busy() && it.copy.is_some()).await;
    assert!(plan(&near).unwrap().steps[0].copy, "{:?}", plan(&near));

    it.wire.mend();
    until_row(&mut near, old, "it is back", |it| it.on.as_ref().unwrap().away.is_none()).await;
    let there = ThingId::new();
    near.does(Act::GoOn { thing: here, new: there, on: Some(desk) }).await;
    until_row(&mut far, there, "it is there", |it| !it.name.is_empty()).await;
    let step = plan(&near).unwrap().steps[0].clone();
    assert!(step.on.is_some() && !step.copy, "{step:?}");
    near.does(Act::Plan(plans::DoPlan::Stop { thing: it.boss, step: Some(step.id), seen: None })).await;
    until(&mut near, "it is over", |s| !plan(s).unwrap().steps[0].at_work()).await;
    let (step, times) = plan(&near).map(|it| (it.steps[0].id, it.steps[0].before.len() as u32)).unwrap();
    near.does(Act::Plan(plans::DoPlan::Again { thing: it.boss, step, times })).await;
    until(&mut near, "it is begun again", |s| plan(s).unwrap().steps[0].thing.is_some_and(|it| it != there)).await;
}

/// Its session waits in a call for the answer. The call ends at once with who goes on.
#[tokio::test]
async fn a_call_that_waits_is_told_who_goes_on() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, &starts("Prices", "say Ready")).await;
    let old = helper(&mut far, it.boss, "Prices").await.id;
    until(&mut near, "its first answer", |s| came(s, it.boss).len() == 1).await;
    asks(&mut near, it.boss, &tool("say", json!({"to": old.0, "words": "say One\nwait", "wait": true}))).await;
    until_row(&mut near, old, "it works", |it| it.busy() && !it.line.starts_with("On its way")).await;
    near.does(Act::GoOn { thing: old, new: ThingId::new(), on: None }).await;
    until(&mut near, "the call ends", |s| answers(s).contains("\"Prices 2\" goes on with its work.")).await;
}

/// Nova is started anew between the stop and the press. What came of the finished parts is read from the disk, and the next
/// one is asked for what is missing alone.
#[tokio::test]
async fn after_a_new_start_only_what_is_missing_is_asked_for() {
    let (mut it, mut near, mut far) = Two::new().await;
    let old = four_of_six(&it, &mut near, &mut far).await;
    near.does(Act::Stop { thing: old }).await;
    it.ends(0);
    it.starts(0);
    let mut near = it.seat(0).await;
    near.open(it.boss);
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    let row = until_row(&mut near, new, "it is done here", |it| !it.busy() && it.relay.done == 6).await;
    assert_eq!((row.relay.of, row.on.is_none()), (6, true));
    let told = it.told(0);
    let order = told.split("Another helper had this task before you").nth(1).expect(&told);
    let missing =
        order.split("This is missing, and it is all that you do").nth(1).expect(order).split("</data").next().unwrap();
    let missing = missing.split("start fine").next().unwrap();
    assert!(missing.contains("- Five") && missing.contains("- Six"), "{missing}");
    assert!(["One", "Two", "Three", "Four"].iter().all(|it| !missing.contains(&format!("- {it}"))), "{missing}");
    assert!((1..=4).all(|n| count(order, &format!("costs {n} euros")) == 1), "{order}");
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    quiet(&mut near).await;
    let all = came(&near, it.boss);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!((1..=4).all(|n| count(&all[0], &format!("costs {n} euros")) == 1), "{}", all[0]);
}

/// A yes for always, given at one computer, is none at the next. There it asks anew, and it may what may be done there.
#[tokio::test]
async fn a_yes_that_was_given_there_is_asked_again_here() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Asks) }).await;
    let words = "say One costs 1 euros\nplan +One, Run rm -r old\nask rm -r old\nhold\nsay It is gone";
    asks(&mut near, it.boss, &starts("Prices", words)).await;
    let old = helper(&mut far, it.boss, "Prices").await.id;
    until_row(&mut near, old, "it asks there", |it| it.mark == Mark::Asks).await;
    near.open(old);
    until(&mut near, "the question", |s| question(s, old).is_some()).await;
    let ask = question(&near, old).unwrap();
    near.does(Act::Answer { ask, answer: Answer::AllowAlways }).await;
    until_row(&mut near, old, "it goes on there", |it| it.busy() && it.mark != Mark::Asks && it.allowed).await;
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    let row = until_row(&mut near, new, "it asks here", |it| it.mark == Mark::Asks).await;
    assert!(!row.allowed && row.on.is_none(), "{row:?}");
    until_told(&it, 0, "rights Asks").await;
}

/// Before the press it stands beside the name of a computer where the project is missing or in another state. The same project
/// is found by its repository, and a question that needs no files needs no folder.
#[tokio::test]
async fn it_is_said_before_the_press_where_the_project_is_not_the_same() {
    let (it, mut near, _far) = Two::new().await;
    let begins = |name: &str, words: &str| tool("start", json!({"name": name, "words": words}));
    asks(&mut near, it.boss, &begins("Asks", "say Only a question\nwait")).await;
    let asks_only = helper(&mut near, it.boss, "Asks").await.id;
    asks(&mut near, it.boss, &begins("Writes", "edit new.txt here\nsay Written\nwait")).await;
    let writes = helper(&mut near, it.boss, "Writes").await.id;
    near.open(writes);
    until(&mut near, "it wrote", |s| answers(s).contains("Written")).await;
    let (url, there) = ("git@example.com:acme/shop.git", it.shop(1));
    let head = |at: &Path| {
        let out = Command::new("git").current_dir(at).args(["rev-parse", "HEAD"]).output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let was = head(&there);
    let commit = ["-c", "user.name=P", "-c", "user.email=p@example.com", "commit", "-q", "--allow-empty", "-m", "More"];
    let cases: [(&[&[&str]], &[&[&str]], Option<&str>); 5] = [
        (&[], &[], None),
        (
            &[&["remote", "set-url", "origin", "https://example.com/acme/other.git"]],
            &[&["remote", "set-url", "origin", url]],
            Some("does not have this project"),
        ),
        (
            &[&["checkout", "-q", "-b", "till"]],
            &[&["checkout", "-q", "main"]],
            Some("the project is on the branch till there"),
        ),
        (&[&["checkout", "-q", "--detach"]], &[&["checkout", "-q", "main"]], Some("the project is on no branch there")),
        (&[&commit], &[&["reset", "-q", "--hard", &was]], Some("the project is at another commit there")),
    ];
    for (before, after, why) in cases {
        before.iter().for_each(|it| git(&there, it));
        for (id, why) in [(writes, why), (asks_only, None)] {
            let all = places(&mut near, id).await;
            let all: Vec<_> = all.iter().map(|it| (&*it.name, it.why.as_deref())).collect();
            assert_eq!(all, [("Laptop", None), ("Desk", why)], "{before:?}");
        }
        after.iter().for_each(|it| git(&there, it));
    }
    it.wire.cut();
    let is_away = async {
        while places(&mut near, writes).await.iter().all(|it| it.why.as_deref() != Some("away")) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    timeout(LONG_ENOUGH, is_away).await.expect("Desk is away");
}

/// What the stopped one had read stays, too. Its computer says it only with the end of the turn, so after somebody else took
/// over, and it still goes to the session that asked.
#[tokio::test]
async fn the_pages_behind_the_finished_parts_stay() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let read = tool("read", json!({"what": "https://harbour.example/ferry"}));
    let words = [&*read, "say One costs 1 euro", "plan +One, Two", "hold"].join("\n");
    asks(&mut near, it.boss, &starts("Ferry", &words)).await;
    let old = helper(&mut far, it.boss, "Ferry").await.id;
    let page = |s: &Seat| rows(s).into_values().find(|it| matches!(it.kind, Kind::Page { .. })).map(|it| it.id);
    until(&mut far, "its page", |s| page(s).is_some()).await;
    far.up(&Up::Pages(vec![page(&far).unwrap()]));
    let shows = async {
        loop {
            if let Down::Page(ask) = far.hear().await.unwrap() {
                let (address, text) = ("https://harbour.example/ferry".to_owned(), "One costs 1 euro.".to_owned());
                let seen = nova_model::sources::Seen { address, title: "The ferry".into(), ..Default::default() };
                let answer = PageAnswer { ok: true, text, read: vec![seen], ..PageAnswer::default() };
                far.up(&Up::Paged { id: ask.id, answer });
            }
            if rows(&far)[&old].relay.done == 1 {
                break;
            }
        }
    };
    timeout(LONG_ENOUGH, shows).await.expect("the first part is done");
    until_row(&mut near, old, "one is done", |it| it.relay.done == 1).await;
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    until_row(&mut near, new, "both are done", |it| it.relay.done == 2 && !it.busy()).await;
    until_row(&mut far, old, "it is stopped there", |it| !it.busy()).await;
    quiet(&mut near).await;

    asks(&mut near, it.boss, "say One costs 1 euro [s\nmore 1].").await;
    let named = |s: &Seat| {
        let ends = s.items().into_iter().filter(|item| item.thing == it.boss);
        let reads = ends.filter_map(|it| if let Body::Ended(end) = it.body { end.read } else { None });
        let pages = reads.flat_map(|it| it.pages).map(|it| (it.n, it.address, it.on));
        pages.collect::<Vec<_>>()
    };
    let is = (1, "https://harbour.example/ferry".to_owned(), Some("Desk".to_owned()));
    until(&mut near, "the page of the stopped one", |s| named(s).contains(&is)).await;
}

/// The finished parts name their pages by the list of the one that was stopped, and what comes now by the list of the next one.
#[tokio::test]
async fn a_number_in_a_finished_part_still_means_its_own_page() {
    let (it, mut near, _far) = Two::new().await;
    near.open(it.boss);
    let read = |what: &str| tool("read", json!({"what": format!("https://{what}.example/ferry")}));
    let words = [&*read("harbour"), &read("island"), "say One costs 1 euro [s", "more 2].", "plan +One, Two", "hold"];
    asks(&mut near, it.boss, &tool("start", json!({"name": "Ferry", "words": words.join("\n")}))).await;
    let old = helper(&mut near, it.boss, "Ferry").await.id;
    let mut there = std::collections::HashSet::new();
    let shows = async {
        loop {
            let all: Vec<_> = rows(&near)
                .into_values()
                .filter_map(|it| if let Kind::Page { url, .. } = it.kind { Some((it.id, url)) } else { None })
                .collect();
            if all.len() > there.len() {
                there = all.iter().map(|it| it.0).collect();
                near.up(&Up::Pages(there.iter().copied().collect()));
            }
            if let Down::Page(ask) = near.hear().await.unwrap() {
                let address = all.iter().find(|it| it.0 == ask.page).unwrap().1.clone();
                let seen = nova_model::sources::Seen { address, title: "The ferry".into(), ..Default::default() };
                let answer = PageAnswer { ok: true, text: "1 euro.".into(), read: vec![seen], ..PageAnswer::default() };
                near.up(&Up::Paged { id: ask.id, answer });
            }
            if rows(&near).get(&old).is_some_and(|it| it.relay.done == 1) {
                break;
            }
        }
    };
    timeout(LONG_ENOUGH, shows).await.expect("the first part is done");
    let new = ThingId::new();
    near.does(Act::GoOn { thing: old, new, on: None }).await;
    lets_go(&it, 0);
    until_row(&mut near, new, "both are done", |it| it.relay.done == 2 && !it.busy()).await;
    until(&mut near, "what came of it", |s| !came(s, it.boss).is_empty()).await;
    quiet(&mut near).await;
    let text = came(&near, it.boss).join("\n");
    let mark =
        text.split("One costs 1 euro ").nth(1).and_then(|it| it.split_inclusive(']').next()).expect("its number");
    // Whoever asked names it in an answer, and behind it stands the page of the finished part.
    asks(&mut near, it.boss, &format!("say It costs 1 euro {mark}.")).await;
    let read = |s: &Seat| {
        let ends = s.items().into_iter().filter(|item| item.thing == it.boss);
        ends.filter_map(|it| if let Body::Ended(end) = it.body { end.read } else { None }).last()
    };
    until(&mut near, "what was read for it", |s| read(s).is_some()).await;
    let read = read(&near).unwrap();
    let island = read.pages.iter().find(|it| it.address.contains("island")).map(|it| it.n);
    let island = island.expect("its page came along");
    assert_eq!(mark, format!("[s{island}]"), "{text}");
}
