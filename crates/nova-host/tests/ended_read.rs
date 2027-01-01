//! What a reader of `again.rs` found: ways in which a talk goes on that the person had stopped, or does a thing twice.
//! Each asks for what should be.
#![allow(clippy::unwrap_used)]

use crate::{
    desk::{puppet::*, *},
    leave::Asks,
};
use nova_agents::{Event, Tell};
use nova_model::*;
use std::{path::Path, sync::atomic::Ordering::SeqCst, time::Duration};

const GOES_ON: &str = "Nova ended in the middle of this, and it goes on.";

fn may(key: &str, target: &str) -> Event {
    Event::Ask {
        key: key.into(),
        kind: AskKind::Permission { tool: Tool::Run, target: target.into(), always: false },
        text: "May I run this?".into(),
        why: String::new(),
        wants: Wants::Leave,
        helper: None,
        site: None,
    }
}

/// What it is told next, and the turn has begun.
async fn begins(p: &mut Program) -> (String, String) {
    loop {
        if let Tell::Say { key, text, .. } = p.hear().await {
            p.tell(Event::Began(Some(key.clone()))).await;
            return (key, text);
        }
    }
}

/// A session at work, and it asks these. Then the engine is gone, and another one is there. Its programs begin that slowly.
async fn cut(folder: &Path, asks: &[&str], behind: Option<&str>, slow: u64) -> (Programs, Here, Window, ThingId) {
    let asks = asks.iter().enumerate().map(|(n, target)| may(&n.to_string(), target)).collect();
    cut_at(folder, asks, behind, slow).await
}

async fn cut_at(folder: &Path, asks: Vec<Event>, behind: Option<&str>, slow: u64) -> (Programs, Here, Window, ThingId) {
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder, &[&a]);
    let mut w = Window::open(folder);
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "send the letters").await;
    let mut p = programs.next().await;
    p.begin().await;
    let many = asks.len();
    for ask in asks {
        p.tell(ask).await;
    }
    w.until("its questions", |w| w.asks(thing).len() == many && w.busy(thing)).await;
    if let Some(text) = behind {
        w.say(thing, text).await;
    }
    drop(w);
    drop(host);
    a.slow.store(slow, SeqCst);
    let host = Here::start(folder, &[&a]);
    let mut w = Window::open(folder);
    w.look_at(thing).await;
    w.until("its end", |w| w.things.contains_key(&thing) && w.ends(thing) == [Why::CutOff]).await;
    (programs, host, w, thing)
}

/// A: the person stops it at its question. What waited behind the turn is not sent, and an answer to another question, about
/// something else, may not send it.
#[tokio::test]
async fn what_waited_behind_a_question_that_was_stopped_never_goes_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::quick(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let ask =
        |of: &str| format!("tool ask {}\nsay Fine", serde_json::json!({"question": of, "answers": ["Yes", "No"]}));
    w.say(thing, &ask("Publish it?")).await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    let waits = w.say(thing, "say and tell everybody").await;
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("it stands", |w| w.things.contains_key(&thing) && !w.ends(thing).is_empty()).await;
    w.wait(300).await;
    println!("after the start: {:?} {:?}", w.sent(waits), w.ends(thing));
    if w.sent(waits) != Some(Sent::NotSent) {
        panic!("it was no question in a turn");
    }
    w.ok(Act::Stop { thing }).await;
    w.until("it is stopped", |w| !w.busy(thing)).await;
    assert_eq!(w.asks(thing)[0].state, AskState::Over);
    // Another day, another matter. What it hears with the first message is a matter of the test below.
    w.say(thing, "say Hello").await;
    w.ended(thing, 2).await;
    w.say(thing, &ask("Which colour?")).await;
    w.until("the other question", |w| w.asks(thing).len() == 2).await;
    w.until("it rests with it", |w| w.words(thing).contains(&"Fine") && w.thing(thing).mark == Mark::Asks).await;
    w.ok(Act::Answer { ask: w.asks(thing)[1].id, answer: Answer::Picked(vec![0]) }).await;
    w.wait(2_500).await;
    let told = times_told(folder.path(), "say and tell everybody");
    assert_eq!((w.sent(waits), told), (Some(Sent::NotSent), 0), "it went by itself, though the person had stopped it");
}

/// B: who stopped it at its question does not want it to go on. The agent hears nothing else with the next message.
#[tokio::test]
async fn after_a_stop_at_its_question_nobody_tells_it_to_go_on() {
    let folder = tempfile::tempdir().unwrap();
    let (mut programs, _host, mut w, thing) = cut(folder.path(), &["send letters/one.txt"], None, 0).await;
    w.ok(Act::Stop { thing }).await;
    w.until("it is stopped", |w| !w.busy(thing)).await;
    w.say(thing, "What is the time?").await;
    let mut p = programs.next().await;
    let (_, text) = begins(&mut p).await;
    assert!(!text.contains("go on"), "it was stopped, and hears:\n{text}");
}

/// C: a yes, and a stop right after it. The next turn is about something else, and what it wants to run is asked.
#[tokio::test]
async fn a_yes_that_was_stopped_before_anybody_heard_it_counts_no_more() {
    let folder = tempfile::tempdir().unwrap();
    let (mut programs, _host, mut w, thing) = cut(folder.path(), &["send letters/one.txt"], None, 1_500).await;
    w.ok(Act::Answer { ask: w.asks(thing)[0].id, answer: Answer::Allow }).await;
    w.ok(Act::Stop { thing }).await;
    w.until("it is stopped", |w| !w.busy(thing)).await;
    w.say(thing, "What is the time?").await;
    let mut p = programs.next().await;
    begins(&mut p).await;
    p.tell(may("7", "send letters/one.txt")).await;
    w.wait(1_500).await;
    assert_eq!(w.asks(thing).len(), 2, "it ran without a question");
}

/// D: Nova goes on by itself only soon after the end, and not when the person wanted the next one. Here its agent had not
/// begun yet when the second end came.
#[tokio::test]
async fn what_had_not_begun_to_go_on_does_not_go_on_after_a_night() {
    not_begun(false).await;
}

#[tokio::test]
async fn what_had_not_begun_to_go_on_does_not_go_on_after_a_quit() {
    not_begun(true).await;
}

async fn not_begun(quit: bool) {
    {
        let folder = tempfile::tempdir().unwrap();
        let (mut programs, host, w, thing) = cut(folder.path(), &[], None, 20_000).await;
        assert!(w.busy(thing), "it goes on");
        if quit {
            // Any other program will do.
            let other = Path::new(env!("CARGO_BIN_EXE_nova-host"));
            let mut asks = Asks::of(folder.path(), other).await;
            asks.say(other, true);
            asks.until(Stays::Leaves).await;
        }
        drop((w, host));
        if !quit {
            let then = std::time::SystemTime::now() - Duration::from_secs(9 * 60 * 60);
            let alive = std::fs::File::options().write(true).open(folder.path().join("alive")).unwrap();
            alive.set_modified(then).unwrap();
        }
        while programs.came().is_some() {}
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.wait(1_500).await;
        assert!(programs.none(), "it goes on, quit: {quit}");
    }
}

/// E: its message may not have come, so the person sends it again while the agent starts. The agent gets it once.
#[tokio::test]
async fn a_message_that_goes_along_is_not_sent_a_second_time() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let item = w.say(thing, "send the letters").await;
    let mut p = programs.next().await;
    // It has it, and does not say so.
    let Tell::Say { .. } = p.hear().await else { panic!("not a message") };
    drop((w, host));
    a.slow.store(1_500, SeqCst);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("its end", |w| w.ends(thing) == [Why::CutOff]).await;
    println!("it stands as {:?}, and again: {:?}", w.sent(item), w.act(Act::SendAgain { item }).await);
    let mut p = programs.next().await;
    let (key, one) = begins(&mut p).await;
    p.end(key, Why::Done).await;
    w.wait(1_500).await;
    let mut all = vec![one];
    while let Ok(Tell::Say { text, .. }) = tokio::time::timeout(Duration::from_millis(500), p.hear()).await {
        all.push(text);
    }
    let times: usize = all.iter().map(|it| it.matches("send the letters").count()).sum();
    assert_eq!(times, 1, "{all:#?}");
}

/// F: two steps at once each ask. It goes on only when the person has answered both, or the second one is asked twice, and
/// done twice.
#[tokio::test]
async fn it_waits_for_the_answer_to_each_of_its_questions() {
    let folder = tempfile::tempdir().unwrap();
    let all = ["send letters/one.txt", "send letters/two.txt"];
    let (mut programs, _host, mut w, thing) = cut(folder.path(), &all, None, 0).await;
    w.ok(Act::Answer { ask: w.asks(thing)[0].id, answer: Answer::Allow }).await;
    w.wait(1_000).await;
    let Some(mut p) = programs.came() else { return };
    // It goes on after the first answer. It had none for the other step, so it asks for that again.
    begins(&mut p).await;
    p.tell(may("8", all[1])).await;
    w.wait(500).await;
    let open = |it: &&Ask| {
        let of = matches!(&it.kind, AskKind::Permission { target, .. } if target == all[1]);
        of && it.state == AskState::Open
    };
    assert_eq!(w.asks(thing).into_iter().filter(open).count(), 1, "one step, two questions, and each yes does it");
}

/// G: a session was put away while its helper worked. After the end of the engine neither goes on by itself.
#[tokio::test]
async fn a_helper_of_a_session_that_was_put_away_does_not_go_on() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let start = serde_json::json!({"words": "say Counting\nwait", "name": "Helper"});
    w.say(thing, &format!("tool start {start}\nsay Begun")).await;
    w.until("the helper", |w| w.things.values().any(|it| it.from == Some(thing) && it.name == "Helper")).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(helper).await;
    w.until("its words", |w| w.words(helper) == ["Counting"]).await;
    w.ok(Act::Settle { id: thing, settled: true, at: None }).await;
    w.wait(300).await;
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.look_at(helper).await;
    w.until("its end", |w| !w.ends(helper).is_empty()).await;
    w.wait(1_500).await;
    assert_eq!(w.words(helper), ["Counting"], "it went on");
}

/// The same after a night: nobody finds an agent at work, also none that works for another.
#[tokio::test]
async fn a_helper_does_not_go_on_after_a_night_either() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let start = serde_json::json!({"words": "say Counting\nwait", "name": "Helper"});
    w.say(thing, &format!("tool start {start}\nsay Begun")).await;
    w.until("the helper", |w| w.things.values().any(|it| it.from == Some(thing) && it.name == "Helper")).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(helper).await;
    w.until("its words", |w| w.words(helper) == ["Counting"]).await;
    host.kill();
    let then = std::time::SystemTime::now() - Duration::from_secs(9 * 60 * 60);
    let alive = std::fs::File::options().write(true).open(folder.path().join("alive")).unwrap();
    alive.set_modified(then).unwrap();
    host.start_again();
    let mut w = Window::open(folder.path());
    w.look_at(helper).await;
    w.until("its end", |w| !w.ends(helper).is_empty()).await;
    w.wait(1_500).await;
    assert_eq!(w.words(helper), ["Counting"], "it went on");
}

/// H: a stop that was pressed holds, also when the engine is gone before the agent has heard it.
#[tokio::test]
async fn a_stop_right_before_the_end_of_the_engine_holds() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "say Begun\ndeaf\nwait").await;
    w.until("its words", |w| w.words(thing) == ["Begun"]).await;
    w.ok(Act::Stop { thing }).await;
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("its end", |w| !w.ends(thing).is_empty()).await;
    w.wait(1_000).await;
    assert_eq!((times_told(folder.path(), GOES_ON), w.busy(thing)), (0, false));
}

/// Both have an answer: it goes on once, with both, and each yes is one for its own step.
#[tokio::test]
async fn it_goes_on_with_the_answers_to_all_of_its_questions_together() {
    let folder = tempfile::tempdir().unwrap();
    let all = ["send letters/one.txt", "send letters/two.txt"];
    let (mut programs, _host, mut w, thing) = cut(folder.path(), &all, Some("and then the roof"), 0).await;
    w.ok(Act::Answer { ask: w.asks(thing)[1].id, answer: Answer::Allow }).await;
    w.wait(300).await;
    assert!(programs.none() && w.things[&thing].mark == Mark::Asks, "one of them is still open");
    w.ok(Act::Answer { ask: w.asks(thing)[0].id, answer: Answer::Deny }).await;
    let mut p = programs.next().await;
    let (key, text) = begins(&mut p).await;
    let parts =
        [GOES_ON, "send letters/two.txt\nMy answer: Yes, do it.", "send letters/one.txt\nMy answer: No, do not do it."];
    assert_eq!(parts.map(|it| text.matches(it).count()), [1; 3], "{text}");
    p.tell(may("7", all[1])).await;
    p.tell(may("8", all[0])).await;
    w.until("the one it was refused", |w| w.asks(thing).len() == 3).await;
    w.wait(300).await;
    assert_eq!(w.asks(thing).len(), 3, "a yes was given for the other one");
    p.end(key, Why::Done).await;
    let (_, text) = begins(&mut p).await;
    assert!(text.contains("and then the roof"), "{text}");
}

/// After a night whoever waited for a helper is not set going by its end either. It hears that with what the person says next.
#[tokio::test]
async fn after_a_night_nobody_is_set_going_by_a_helper_that_was_cut_off() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let start = serde_json::json!({"words": "say Counting\nwait", "name": "Helper"});
    w.say(thing, &format!("tool start {start}\nsay Begun")).await;
    w.until("the helper", |w| w.things.values().any(|it| it.from == Some(thing) && it.name == "Helper")).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(helper).await;
    w.until("its words", |w| w.words(helper) == ["Counting"]).await;
    w.until("the session rests", |w| w.ends(thing).len() == 1 && w.words(thing).contains(&"Begun")).await;
    host.kill();
    let then = std::time::SystemTime::now() - Duration::from_secs(9 * 60 * 60);
    let alive = std::fs::File::options().write(true).open(folder.path().join("alive")).unwrap();
    alive.set_modified(then).unwrap();
    host.start_again();
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.look_at(helper).await;
    w.until("its end", |w| !w.ends(helper).is_empty()).await;
    w.wait(1_500).await;
    assert_eq!((w.ends(thing).len(), w.busy(thing), w.busy(helper)), (1, false, false));
    w.say(thing, "say Morning").await;
    w.until("it hears of its helper", |_| {
        told(folder.path()).iter().any(|it| it.contains("was cut off in the middle"))
    })
    .await;
}

/// The person writes something else than an answer. That is the end of what stood there: no answer sets it going any more,
/// and what waited behind the question is not sent.
#[tokio::test]
async fn new_words_at_its_question_end_what_was_cut_off() {
    let folder = tempfile::tempdir().unwrap();
    let all = ["send letters/one.txt"];
    let (mut programs, _host, mut w, thing) = cut(folder.path(), &all, Some("and then the roof"), 0).await;
    let ask = w.asks(thing)[0].id;
    w.say(thing, "What is the time?").await;
    let mut p = programs.next().await;
    let (key, text) = begins(&mut p).await;
    assert!(text.contains("What is the time?") && !text.contains("go on"), "{text}");
    p.end(key, Why::Done).await;
    w.until("it is done", |w| w.ends(thing) == [Why::CutOff, Why::Done] && !w.busy(thing)).await;
    assert_eq!(w.asks(thing)[0].state, AskState::Over);
    assert_eq!(w.no(Act::Answer { ask, answer: Answer::Allow }).await, NoCode::Late, "a late yes counts");
    w.wait(300).await;
    assert!(!w.busy(thing) && w.ends(thing).len() == 2, "what waited went all the same");
}

/// One question of several has an answer, and the person writes something else before the next one. What they said stands at its
/// question as answered, so its agent hears it too, with those words. A yes to a step is over with what was cut off.
#[tokio::test]
async fn an_answer_that_waited_for_another_one_is_heard_with_the_next_words() {
    let folder = tempfile::tempdir().unwrap();
    let which = Event::Ask {
        key: "0".into(),
        kind: AskKind::Choice { options: vec![], many: false, free: true },
        text: "Which colour?".into(),
        why: String::new(),
        wants: Wants::Leave,
        helper: None,
        site: None,
    };
    let asks = vec![which, may("1", "send letters/one.txt"), may("2", "send letters/two.txt")];
    let (mut programs, _host, mut w, thing) = cut_at(folder.path(), asks, None, 0).await;
    w.ok(Act::Answer { ask: w.asks(thing)[0].id, answer: Answer::Words("Red".into()) }).await;
    w.ok(Act::Answer { ask: w.asks(thing)[1].id, answer: Answer::Allow }).await;
    w.wait(300).await;
    assert!(programs.none(), "one of them is still open");
    w.say(thing, "Make it large").await;
    let mut p = programs.next().await;
    let (key, text) = begins(&mut p).await;
    assert!(text.starts_with("Make it large") && !text.contains("Yes, do it"), "{text}");
    assert_eq!(text.matches("You asked: Which colour?\nMy answer: Red").count(), 1, "{text}");
    p.end(key, Why::Done).await;
    w.say(thing, "And blue").await;
    let (_, text) = begins(&mut p).await;
    assert!(!text.contains("Which colour?"), "it is said again: {text}");
}

/// The person puts it away as it stands at its question, and brings it back another day.
#[tokio::test]
async fn a_session_that_is_put_away_at_its_question_does_not_go_on() {
    let folder = tempfile::tempdir().unwrap();
    let all = ["send letters/one.txt"];
    let (mut programs, _host, mut w, thing) = cut(folder.path(), &all, Some("and then the roof"), 0).await;
    w.ok(Act::Settle { id: thing, settled: true, at: None }).await;
    w.until("nothing stands there", |w| w.asks(thing)[0].state == AskState::Over && !w.busy(thing)).await;
    assert!(w.thing(thing).mark != Mark::Asks, "its row still asks");
    w.ok(Act::Settle { id: thing, settled: false, at: None }).await;
    w.say(thing, "What is the time?").await;
    let mut p = programs.next().await;
    let (_, text) = begins(&mut p).await;
    assert!(!text.contains("go on") && !text.contains("the roof"), "{text}");
}

/// It waited for a command as the engine ended, and Nova was about to tell it. Then the person quit, or a night went by.
async fn waited_and_not_begun(quit: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let call = Call { tool: Tool::Run, target: "cargo test".into(), behind: true, ..Call::default() };
    p.tell(Event::Call { part: "job".into(), call }).await;
    p.tell(Event::Left(1, vec!["cargo test".into()])).await;
    p.end(key, Why::Done).await;
    w.until("its end", |w| w.ends(thing).len() == 1).await;
    drop((w, host));
    a.slow.store(20_000, SeqCst);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("it goes on", |w| w.things.contains_key(&thing) && w.busy(thing)).await;
    if quit {
        let other = Path::new(env!("CARGO_BIN_EXE_nova-host"));
        let mut asks = Asks::of(folder.path(), other).await;
        asks.say(other, true);
        asks.until(Stays::Leaves).await;
    }
    drop((w, host));
    if !quit {
        let then = std::time::SystemTime::now() - Duration::from_secs(9 * 60 * 60);
        let alive = std::fs::File::options().write(true).open(folder.path().join("alive")).unwrap();
        alive.set_modified(then).unwrap();
    }
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.wait(1_500).await;
    assert!(programs.none(), "it goes on, quit: {quit}");
}

#[tokio::test]
async fn one_that_waited_and_had_not_begun_does_not_go_on_after_a_quit() {
    waited_and_not_begun(true).await;
}

#[tokio::test]
async fn one_that_waited_and_had_not_begun_does_not_go_on_after_a_night() {
    waited_and_not_begun(false).await;
}

/// It had set a timer before the turn that stood at a question. After a stop there nobody tells it to go on, for that neither.
#[tokio::test]
async fn after_a_stop_at_its_question_a_lost_timer_does_not_send_it_on() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "look at the build in five minutes").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let call = Call { tool: Tool::Other("ScheduleWakeup".into()), state: CallState::Done, ..Call::default() };
    p.tell(Event::Call { part: "timer".into(), call }).await;
    p.tell(Event::Left(0, vec![])).await;
    p.end(key, Why::Done).await;
    w.until("its end", |w| w.ends(thing).len() == 1).await;
    w.say(thing, "send the letters").await;
    p.begin().await;
    p.tell(may("1", "send letters/one.txt")).await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    drop((w, host));
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("its end", |w| w.things.contains_key(&thing) && w.ends(thing) == [Why::Done, Why::CutOff]).await;
    w.ok(Act::Stop { thing }).await;
    w.until("it is stopped", |w| !w.busy(thing)).await;
    w.say(thing, "What is the time?").await;
    let mut p = programs.next().await;
    let (_, text) = begins(&mut p).await;
    assert!(!text.contains("go on"), "it was stopped, and hears:\n{text}");
}

/// It stands at a question to the person, and what a helper of it found comes meanwhile. That is no answer: nobody tells it to
/// go on with what was cut off, and the question does not come a second time.
#[tokio::test]
async fn what_comes_of_a_helper_is_no_answer_to_its_question() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread().await;
    let start = serde_json::json!({"words": "say Counting\nwait", "name": "Helper"});
    w.say(thing, &format!("tool start {start}\nask rm -rf /")).await;
    w.until("the helper", |w| w.things.values().any(|it| it.from == Some(thing) && it.name == "Helper")).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(helper).await;
    w.until("its words", |w| w.words(helper) == ["Counting"]).await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.look_at(helper).await;
    w.until("the helper is done", |w| w.words(helper).contains(&"I went on")).await;
    w.wait(4_000).await;
    assert_eq!(w.asks(thing)[0].state, AskState::Open);
    let heard: Vec<_> = told(folder.path()).into_iter().filter(|it| it.contains(GOES_ON)).collect();
    assert!(heard.is_empty(), "its question is open, and it is told to go on: {heard:#?}");
}

/// Nova was about to tell it what ended with the engine, and the person stops it there. Nothing goes on, also not after one
/// more end, and with their next words it hears what it lost.
#[tokio::test]
async fn a_stop_before_it_heard_what_it_lost_holds_and_it_hears_that_later() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let call = Call { tool: Tool::Run, target: "cargo test".into(), behind: true, ..Call::default() };
    p.tell(Event::Call { part: "job".into(), call }).await;
    p.tell(Event::Left(1, vec!["cargo test".into()])).await;
    p.end(key, Why::Done).await;
    w.until("its end", |w| w.ends(thing).len() == 1).await;
    drop((w, host));
    a.slow.store(20_000, SeqCst);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("it goes on", |w| w.things.contains_key(&thing) && w.busy(thing)).await;
    w.ok(Act::Stop { thing }).await;
    w.until("it is stopped", |w| !w.busy(thing) && w.ends(thing) == [Why::Done, Why::Stopped]).await;
    drop((w, host));
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.wait(1_500).await;
    assert!(programs.none(), "it goes on after a stop");
    w.say(thing, "What is the time?").await;
    let (_, text) = begins(&mut programs.next().await).await;
    assert!(text.contains("what you waited for ended with it") && text.contains("cargo test"), "{text}");
    assert!(!text.contains("go on"), "{text}");
}

/// The same, and then the person answers, or stops it there. An answer sets it going once, with that answer. A stop ends it.
#[tokio::test]
async fn after_its_helper_came_an_answer_sets_it_going_once() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread().await;
    let start = serde_json::json!({"words": "say Counting\nwait", "name": "Helper"});
    w.say(thing, &format!("tool start {start}\nask rm -rf /")).await;
    w.until("the helper", |w| w.things.values().any(|it| it.from == Some(thing) && it.name == "Helper")).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(helper).await;
    w.until("its words", |w| w.words(helper) == ["Counting"]).await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.look_at(helper).await;
    w.until("the helper is done", |w| w.words(helper).contains(&"I went on")).await;
    w.wait(4_000).await;
    assert_eq!(w.asks(thing)[0].state, AskState::Open);
    let many = || told(folder.path()).iter().filter(|it| it.contains(GOES_ON)).count();
    let before = w.ends(thing).len();
    w.ok(Act::Answer { ask: w.asks(thing)[0].id, answer: Answer::Allow }).await;
    w.ended(thing, before + 1).await;
    w.wait(500).await;
    let yes = told(folder.path()).iter().filter(|it| it.contains("My answer: Yes, do it.")).count();
    assert_eq!((many(), yes), (1, 1));
    w.say(thing, "say Hello").await;
    w.ended(thing, before + 2).await;
    assert_eq!(many(), 1, "it is told a second time");
}

#[tokio::test]
async fn after_its_helper_came_a_stop_ends_it() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread().await;
    let start = serde_json::json!({"words": "say Counting\nwait", "name": "Helper"});
    w.say(thing, &format!("tool start {start}\nask rm -rf /")).await;
    w.until("the helper", |w| w.things.values().any(|it| it.from == Some(thing) && it.name == "Helper")).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(helper).await;
    w.until("its words", |w| w.words(helper) == ["Counting"]).await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.look_at(helper).await;
    w.until("the helper is done", |w| w.words(helper).contains(&"I went on")).await;
    w.wait(4_000).await;
    assert_eq!(w.asks(thing)[0].state, AskState::Open);
    w.ok(Act::Stop { thing }).await;
    w.until("it is stopped", |w| !w.busy(thing) && w.asks(thing)[0].state == AskState::Over).await;
    w.say(thing, "say Hello").await;
    w.until("it answers", |w| w.words(thing).contains(&"Hello")).await;
    assert_eq!(told(folder.path()).iter().filter(|it| it.contains(GOES_ON)).count(), 0);
}

/// The person presses Stop, and the engine ends before it hears that. What goes on by itself is the same work, so the press is
/// for it too, however it goes on.
#[tokio::test]
async fn a_stop_that_was_on_its_way_stops_what_went_on_by_itself() {
    for waited in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        let host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "check").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        if waited {
            let call = Call { tool: Tool::Run, target: "cargo test".into(), behind: true, ..Call::default() };
            p.tell(Event::Call { part: "job".into(), call }).await;
            p.tell(Event::Left(1, vec!["cargo test".into()])).await;
            p.end(key, Why::Done).await;
            w.until("its end", |w| w.ends(thing).len() == 1).await;
        } else {
            p.words("w", "I begin.").await;
            w.until("it is at work", |w| w.words(thing).contains(&"I begin.")).await;
        }
        let press = w.thing(thing).halt(false);
        drop((w, host));
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        let mut p = programs.next().await;
        p.begin().await;
        p.words("w2", "I go on.").await;
        w.until("it went on", |w| w.things.contains_key(&thing) && w.words(thing).contains(&"I go on.")).await;
        w.ok(press).await;
        w.until("it is stopped", |w| !w.busy(thing) && w.ends(thing).last() == Some(&Why::Stopped)).await;
    }
}
