//! A helper is stopped, or its computer goes away, and another one goes on with its work: with what is missing, on this
//! computer or on another.

use super::*;
use nova_model::Fares;

/// Six parts, each with what came of it. It holds after the fourth, and what it does then comes too late.
fn six() -> String {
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
fn lets_go(it: &Two, which: usize) {
    std::fs::write(it.folders[which].path().join("go"), "").unwrap();
}

/// A helper on the second computer that has four of six parts, and that computer is away.
async fn four_of_six(it: &Two, near: &mut Seat, far: &mut Seat) -> ThingId {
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
    until(&mut near, "what came of it", |s| came(s, it.boss).iter().any(|it| it.contains("Six"))).await;
    let told = it.told(0);
    let order = told.split("say ").find(|it| it.contains("One costs 1 euros")).expect(&told);
    assert!(order.contains("Four costs 4 euros") && !order.contains("Five costs"), "what is there it is told: {order}");
    let last = came(&near, it.boss).pop().unwrap();
    for (i, name) in ["One", "Two", "Three", "Four"].iter().enumerate() {
        assert_eq!(last.matches(&format!("{name} costs {} euros", i + 1)).count(), 1, "{last}");
    }
    assert!(["Five", "Six"].iter().all(|it| last.contains(it)) && !last.contains("Five costs"), "{last}");

    // It goes on where nobody hears it, to its end.
    let (row, items) = stands(&it, old).await;
    assert_eq!(row.stands(0), Fares::Aside, "{row:?}");
    lets_go(&it, 1);
    until_told(&it, 1, "began").await;
    far.open(old);
    far.until_said("All six are there").await;
    until_row(&mut far, old, "it rests there", |it| !it.busy()).await;
    let boss = near.talk().len();
    it.wire.mend();
    until_row(&mut far, old, "it is away there, too", |it| it.settled).await;
    let more = async { while near.hear().await.is_ok() {} };
    let _ = timeout(Duration::from_millis(1_500), more).await;
    assert_eq!(near.talk().len(), boss, "nobody wakes: {:?}", near.talk());
    assert!(!rows(&near)[&it.boss].busy());
    let (after, talk) = stands(&it, old).await;
    assert_eq!((after.stands(0), &after.line, talk), (Fares::Aside, &row.line, items));
}
