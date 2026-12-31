//! The host's program is killed at every step of a turn and started again. No message is lost, none is sent twice, and
//! the thread says what happened.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use std::{path::Path, time::Duration};
use tokio::time::sleep;

async fn desk() -> (tempfile::TempDir, Engine, Window, ThingId) {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.thread().await;
    (folder, host, window, thing)
}

async fn until_told(folder: &Path, line: &str) {
    for _ in 0..2000 {
        if told(folder).iter().any(|l| l.starts_with(line)) {
            return;
        }
        sleep(Duration::from_millis(5)).await;
    }
    panic!("the agent was never told: {line}");
}

/// Kills it, starts it again and waits until the window has caught up.
async fn kill(host: &mut Engine, w: &mut Window) {
    let starts = w.starts.len();
    host.kill_and_start();
    w.until("the host again", |w| w.starts.len() > starts).await;
    // An act and its answer: everything asked for before it is there.
    let _ = w.act(Act::Stop { thing: ThingId::new() }).await;
}

#[tokio::test]
async fn kept_but_not_handed_over_it_goes_on_by_itself() {
    let (folder, mut host, mut w, thing) = desk().await;
    let (text, files, how) = ("say hello".into(), vec![], How::Next);
    let item = ItemId::new();
    w.ok(Act::Say { thing, item, text, files, pick: Some(pick("slow")), how, chosen: vec![], by_hand: vec![] }).await;
    until_told(folder.path(), "start slow").await;
    kill(&mut host, &mut w).await;
    assert_eq!(w.sent(item), Some(Sent::Waiting));
    std::fs::write(folder.path().join("go"), "").unwrap();
    w.ended(thing, 1).await;
    assert_eq!((w.sent(item), w.words(thing)), (Some(Sent::Taken), vec!["hello"]));
    assert_eq!(times_told(folder.path(), "say hello"), 1);
}

#[tokio::test]
async fn a_lost_receipt_and_a_dead_engine_do_not_repeat_the_message() {
    let (folder, mut host, w, thing) = desk().await;
    let id = ActId::new();
    let (item, act) = say(thing, "say started\nwait");
    w.send(Up::Do(Do { id, act: act.clone() }));
    until_told(folder.path(), "say say started").await;
    // Lose the window without reading its receipt, then lose the host while the agent waits.
    drop(w);
    host.kill_and_start();
    let mut next = Window::open(folder.path());
    next.look_at(thing).await;
    assert_eq!(next.act_as(id, act).await, Outcome::Ok);
    next.ended(thing, 1).await;
    assert_eq!(next.ends(thing), [Why::CutOff]);
    assert_eq!(next.all(thing).filter(|i| i.id == item).count(), 1);
    next.say(thing, "say still here").await;
    next.ended(thing, 2).await;
    assert_eq!(next.words(thing).last(), Some(&"still here"));
    assert_eq!(times_told(folder.path(), "say started"), 1);
}

#[tokio::test]
async fn handed_over_without_a_sign_it_is_not_sure_and_not_sent_again() {
    let (folder, mut host, mut w, thing) = desk().await;
    let item = w.say(thing, "hush").await;
    until_told(folder.path(), "say hush").await;
    kill(&mut host, &mut w).await;
    w.ended(thing, 1).await;
    assert_eq!((w.sent(item), w.ends(thing)), (Some(Sent::Unsure), vec![Why::CutOff]));
    w.wait(300).await;
    assert_eq!(times_told(folder.path(), "hush"), 1);
    // Only the person sends it again.
    w.ok(Act::SendAgain { item }).await;
    w.until("the second time", |_| times_told(folder.path(), "hush") == 2).await;
}

#[tokio::test]
async fn cut_off_while_words_stream_it_keeps_them_and_goes_on_with_what_waits() {
    let (folder, mut host, mut w, thing) = desk().await;
    let item = w.say(thing, "run make\ntype 5000").await;
    let waits = w.say(thing, "say and push it").await;
    w.until("the first word", |w| w.words(thing).last().is_some_and(|t| t.contains(" 1"))).await;
    // Longer than the time between two saves, and not at the moment of one.
    w.wait(1_400).await;
    // Under load the letters come slower.
    w.until("enough of them", |w| w.words(thing).last().is_some_and(|t| t.len() > 60)).await;
    let seen = w.words(thing).last().unwrap().to_string();
    kill(&mut host, &mut w).await;
    // What waited behind it was never sent, so it goes now, and once.
    w.ended(thing, 2).await;
    assert_eq!((w.sent(item), w.ends(thing)), (Some(Sent::Taken), vec![Why::CutOff, Why::Done]));
    let kept = w.words(thing)[0].to_string();
    // Not a letter that a window has shown is missing.
    assert!(seen.len() > 60 && kept.starts_with(&seen), "{kept}\n{seen}");
    w.assert_closed(thing);
    assert_eq!(w.sent(waits), Some(Sent::Taken));
    assert_eq!((times_told(folder.path(), "run make"), times_told(folder.path(), "say and push")), (1, 1));

    let again = w.say(thing, "say here again").await;
    w.ended(thing, 3).await;
    assert_eq!(w.ends(thing), [Why::CutOff, Why::Done, Why::Done]);
    assert_eq!(w.sent(again), Some(Sent::Taken));
    assert_eq!(w.words(thing), [kept.as_str(), "and push it", "here again"]);
    assert_eq!(times_told(folder.path(), "say here again"), 1);
    assert_eq!(times_told(folder.path(), "run make"), 1);
    assert_eq!(times_told(folder.path(), "say and push"), 1);
    assert!(told(folder.path()).iter().any(|l| l.starts_with("start fine resume=Some(\"talk-1\")")));
}

#[tokio::test]
async fn cut_off_while_a_question_waits_no_answer_counts_any_more() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.ok(Act::Rights(Rights::Asks)).await;
    w.say(thing, "ask rm -rf /").await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    let ask = w.asks(thing)[0].id;
    kill(&mut host, &mut w).await;
    w.ended(thing, 1).await;
    assert_eq!(w.asks(thing)[0].state, AskState::Over);
    assert_eq!(w.no(Act::Answer { ask, answer: Answer::Allow }).await, NoCode::Late);
    // The next question of the same agent has the same name in its program, and is still another one.
    w.say(thing, "ask ls").await;
    w.until("the next question", |w| w.asks(thing).len() == 2).await;
    assert_eq!(w.no(Act::Answer { ask, answer: Answer::Allow }).await, NoCode::Late);
    assert_eq!(w.asks(thing)[1].state, AskState::Open);
    assert!(!told(folder.path()).iter().any(|l| l.starts_with("answer")));
}

#[tokio::test]
async fn cut_off_right_before_the_end_everything_said_is_there() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say first\nsay all of it is done\nwait").await;
    w.until("the words", |w| w.words(thing).len() == 2).await;
    kill(&mut host, &mut w).await;
    w.ended(thing, 1).await;
    assert_eq!(w.words(thing), ["first", "all of it is done"]);
    assert_eq!((w.ends(thing), times_told(folder.path(), "say first")), (vec![Why::CutOff], 1));
    w.assert_closed(thing);
}

/// It woke by itself while the message was on its way, so nobody can know whether it got there.
#[tokio::test]
async fn killed_in_a_turn_of_its_own_the_message_on_its_way_is_unsure() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say asleep\nsleep 200\nwake 60000").await;
    let second = w.say(thing, "say second").await;
    let third = w.say(thing, "say third").await;
    w.until("its own turn", |w| w.words(thing).contains(&"I am back by myself")).await;
    w.until("the message is on its way", |w| w.sent(second) == Some(Sent::Starting)).await;
    kill(&mut host, &mut w).await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::CutOff]);
    assert_eq!([second, third].map(|i| w.sent(i).unwrap()), [Sent::Unsure, Sent::NotSent]);
    w.assert_closed(thing);
    w.wait(300).await;
    assert_eq!(times_told(folder.path(), "say second"), 0);
}

/// The moments between the steps, too: a message each time, and the kill a little later each time.
#[tokio::test]
async fn killed_at_any_moment_nothing_is_lost_or_sent_twice() {
    let (folder, mut host, mut w, thing) = desk().await;
    let mut all = vec![];
    for round in 0..40u64 {
        let id = ActId::new();
        let text = format!("say round {round}.");
        let (item, act) = say(thing, &format!("{text}\nrun make\ntype 3\nran make\nthink so\nsay over"));
        w.send(Up::Do(Do { id, act }));
        all.push((id, item, text));
        w.wait(round * 7 % 97).await;
        host.kill_and_start();
    }
    w.until("every answer", |w| all.iter().all(|(id, ..)| w.done.iter().any(|(done, _)| done == id))).await;
    // The answers come before the thread itself is back, so a message that is not there yet may still come.
    let settled = |w: &Window, item| w.sent(item).is_some_and(|sent| sent != Sent::Waiting);
    w.until("every message, and rest", |w| !w.busy(thing) && all.iter().all(|(_, item, _)| settled(w, *item))).await;
    assert!(w.done.iter().all(|(_, outcome)| *outcome == Outcome::Ok));
    w.assert_closed(thing);
    let mut ways = std::collections::BTreeMap::new();
    for (_, item, text) in &all {
        let sent = w.sent(*item).expect("a message is lost");
        let times = times_told(folder.path(), text);
        *ways.entry(format!("{sent:?}, told {times}")).or_insert(0) += 1;
        match sent {
            Sent::Taken => assert_eq!(times, 1, "{text}"),
            Sent::Unsure => assert!(times <= 1, "{text}"),
            Sent::NotSent => assert_eq!(times, 0, "{text}"),
            other => panic!("{text} ended as {other:?}"),
        }
    }
    println!("{ways:?}");
}

/// An engine that is killed while it starts a program leaves its lock to that one for a few milliseconds, and Windows
/// takes its time, too. The next engine must not take that for another one that runs.
#[tokio::test]
async fn an_engine_starts_although_the_one_before_is_not_quite_gone() {
    let folder = tempfile::tempdir().unwrap();
    let lock = std::fs::File::create(folder.path().join("host.lock")).unwrap();
    lock.try_lock().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.wait(400).await;
    drop(lock);
    w.until("the engine", |w| w.nova.is_some()).await;
}
