//! A helper on another computer that left a command: whoever started it here hears its last answer, too, once.

use super::*;
use nova_model::Fares;

const LEAVES: &str = "behind npm test\nsay Half of it";

/// It told that it waits, and its row here says so.
async fn waits(it: &Two, near: &mut Seat, far: &mut Seat) -> ThingId {
    near.open(it.boss);
    asks(near, it.boss, &starts("Tests", LEAVES)).await;
    let there = helper(far, it.boss, "Tests").await.id;
    until(near, "the first answer", |s| came(s, it.boss).len() == 1).await;
    let first = came(near, it.boss).remove(0);
    assert!(first.contains("still waits for: npm test") && first.contains("Half of it"), "{first}");
    until_row(near, there, "its row waits", |it| it.fares(0) == Fares::Waits).await;
    there
}

/// All that came after the first, once nothing more comes.
async fn after(it: &Two, near: &mut Seat) -> Vec<String> {
    until(near, "a last answer", |s| came(s, it.boss).len() > 1).await;
    let more = async { while near.hear().await.is_ok() {} };
    let _ = timeout(Duration::from_millis(1_500), more).await;
    came(near, it.boss).split_off(1)
}

#[tokio::test]
async fn whoever_waits_for_one_elsewhere_hears_its_last_answer() {
    let (it, mut near, mut far) = Two::new().await;
    let there = waits(&it, &mut near, &mut far).await;
    far.does(Act::Stop { thing: there }).await;
    let last = after(&it, &mut near).await;
    assert!(last.len() == 1 && last[0].contains("what it waited for was stopped"), "{last:?}");
    until_row(&mut near, there, "it waits no more", |it| it.fares(0) != Fares::Waits).await;
}

/// The line broke in the meantime, and both began anew.
#[tokio::test]
async fn the_last_answer_from_elsewhere_comes_after_a_break_and_a_new_start() {
    let (mut it, mut near, mut far) = Two::new().await;
    waits(&it, &mut near, &mut far).await;
    // Its boss goes on by itself where its engine ended, and then the first answer comes to it once more. This is about the last.
    let boss = it.boss;
    until(&mut near, "its boss has read the first answer", |s| {
        let mut rest =
            s.items().into_iter().skip_while(|i| !matches!(&i.body, Body::Said(it) if it.by == Who::Agent(boss)));
        rest.any(|i| matches!(i.body, Body::Ended(_)))
    })
    .await;
    it.wire.cut();
    // With its engine what ran there ends.
    it.ends(1);
    it.starts(1);
    it.ends(0);
    it.starts(0);
    let mut near = it.seat(0).await;
    near.open(it.boss);
    it.wire.mend();
    let last = after(&it, &mut near).await;
    assert!(last.len() == 1 && last[0].contains("is done") && !last[0].contains("Half"), "{last:?}");
}

/// The person presses Stop here, and the command ends there.
#[tokio::test]
async fn stop_here_ends_what_one_elsewhere_waits_for() {
    let (it, mut near, mut far) = Two::new().await;
    let there = waits(&it, &mut near, &mut far).await;
    near.does(Act::Stop { thing: there }).await;
    until_row(&mut far, there, "nothing runs there", |it| it.commands.is_empty() && !it.waits()).await;
    let last = after(&it, &mut near).await;
    assert!(last.len() == 1 && last[0].contains("what it waited for was stopped"), "{last:?}");
}

/// That computer is taken away while a helper there waits. Its row does not wait for ever, and its parent hears it.
#[tokio::test]
async fn one_on_a_computer_that_is_taken_away_waits_for_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    let there = waits(&it, &mut near, &mut far).await;
    it.wire.paired.store(false, SeqCst);
    let row = until_row(&mut near, there, "it is lost", |it| it.on.as_ref().unwrap().lost).await;
    assert_ne!(row.fares(0), Fares::Waits, "{row:?}");
    let last = after(&it, &mut near).await;
    assert!(last.len() == 1 && last[0].contains("may still work there"), "{last:?}");
}

/// Put away here, it leaves nobody waiting.
#[tokio::test]
async fn one_elsewhere_that_is_put_away_here_keeps_nobody_waiting() {
    let (it, mut near, mut far) = Two::new().await;
    let there = waits(&it, &mut near, &mut far).await;
    near.does(Act::Settle { id: there, settled: true, at: None }).await;
    let last = after(&it, &mut near).await;
    assert!(last.len() == 1 && last[0].contains("is done"), "{last:?}");
}

/// Asked again in the meantime, it owes one last answer and not two. Whoever waits further up hears the end as well.
#[tokio::test]
async fn one_elsewhere_that_is_asked_twice_leaves_nobody_waiting_further_up() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let words = starts("Tests", LEAVES);
    asks(&mut near, it.boss, &tool("start", json!({"name": "Mid", "words": words}))).await;
    let mid = helper(&mut near, it.boss, "Mid").await.id;
    let there = helper(&mut far, mid, "Tests").await.id;
    until_row(&mut near, there, "its row waits", |it| it.fares(0) == Fares::Waits).await;
    until(&mut near, "that Mid waits", |s| came(s, it.boss).iter().any(|it| it.contains("still waits for: "))).await;
    let ask = json!({"to": there.0, "words": "say More", "wait": true});
    near.open(mid);
    asks(&mut near, mid, &tool("say", ask)).await;
    until(&mut near, "the answer in the call", |s| answers(s).contains("More\n")).await;
    until_row(&mut near, mid, "it rests", |it| !it.busy()).await;
    near.open(it.boss);
    far.does(Act::Stop { thing: there }).await;
    until(&mut near, "the end", |s| came(s, it.boss).iter().any(|it| it.contains("\"Mid\" is done"))).await;
}
