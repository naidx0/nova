//! The host's program is killed at every step of a turn and started again. No message is lost, none is sent twice, the
//! thread says what happened, and a turn that was cut off goes on once by itself.
#![allow(clippy::unwrap_used)]

use crate::{desk, leave::Asks};

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_model::*;
use std::{
    path::Path,
    time::{Duration, SystemTime},
};
use tokio::time::sleep;

/// What the talk shows of it, and with what the agent hears it.
const GOES_ON: &str = "Nova ended in the middle of this, and it goes on.";

/// What it was told by nobody but Nova.
fn by_itself(w: &Window, thing: ThingId) -> Vec<String> {
    let said = |it: &Item| match &it.body {
        Body::Said(it) if it.by == Who::Agent(thing) => Some(it.text.clone()),
        _ => None,
    };
    w.all(thing).filter_map(said).collect()
}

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
    next.ended(thing, 2).await;
    assert_eq!(next.ends(thing), [Why::CutOff, Why::Done]);
    assert_eq!(next.all(thing).filter(|i| i.id == item).count(), 1);
    next.say(thing, "say still here").await;
    next.ended(thing, 3).await;
    assert_eq!(next.words(thing).last(), Some(&"still here"));
    assert_eq!(times_told(folder.path(), "say started"), 1);
}

#[tokio::test]
async fn handed_over_without_a_sign_its_words_go_along_with_what_goes_on() {
    let (folder, mut host, mut w, thing) = desk().await;
    let item = w.say(thing, "hush").await;
    until_told(folder.path(), "say hush").await;
    kill(&mut host, &mut w).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(item), w.ends(thing)), (Some(Sent::Taken), vec![Why::CutOff, Why::Done]));
    w.wait(300).await;
    // Its own words are not said as new ones: the agent hears that it may have had them.
    assert_eq!(times_told(folder.path(), "hush"), 1);
    let heard = by_itself(&w, thing);
    assert!(heard.len() == 1 && heard[0].contains("it may not have reached you:\nhush"), "{heard:?}");
}

/// An engine that ends again and again would else say the same words to an agent for ever.
#[tokio::test]
async fn it_goes_on_once_and_rests_when_the_next_engine_ends_in_the_same_turn() {
    let (folder, mut host, mut w, thing) = desk().await;
    std::fs::write(folder.path().join("goes-on"), "say Again at it\nwait").unwrap();
    let item = w.say(thing, "say started\nwait").await;
    w.until("its words", |w| w.words(thing) == ["started"]).await;
    kill(&mut host, &mut w).await;
    w.until("it goes on", |w| w.words(thing) == ["started", "Again at it"]).await;
    // Nothing is red: the turn before says nothing of its end, and one quiet line stands behind it.
    let end = w.all(thing).find_map(|i| if let Body::Ended(it) = &i.body { Some(it.clone()) } else { None }).unwrap();
    assert!(end.why == Why::CutOff && end.goes_on.is_some() && w.notes(thing).is_empty(), "{end:?}");
    assert!(w.busy(thing));

    kill(&mut host, &mut w).await;
    w.ended(thing, 2).await;
    w.wait(500).await;
    assert_eq!((w.ends(thing), w.sent(item)), (vec![Why::CutOff; 2], Some(Sent::Taken)));
    assert_eq!((&w.thing(thing).mark, &*w.thing(thing).line), (&Mark::Stopped, "Cut off in the middle."));
    assert_eq!((by_itself(&w, thing).len(), times_told(folder.path(), GOES_ON)), (1, 1));

    // Another turn is another matter.
    w.say(thing, "say once more\nwait").await;
    w.until("its words", |w| w.words(thing).contains(&"once more")).await;
    kill(&mut host, &mut w).await;
    w.until("it goes on", |w| w.words(thing).iter().filter(|it| **it == "Again at it").count() == 2).await;
}

/// After a night without power nobody wants to find nine agents at work. And what the person ended stays ended.
#[tokio::test]
async fn it_rests_when_the_next_engine_comes_after_an_hour_or_the_person_wanted_the_end() {
    for quit in [false, true] {
        let (folder, mut host, mut w, thing) = desk().await;
        w.say(thing, "say started\nwait").await;
        w.until("its words", |w| w.words(thing) == ["started"]).await;
        let starts = w.starts.len();
        if quit {
            let mut asks = Asks::of(folder.path(), &std::env::current_exe().unwrap()).await;
            asks.say(&std::env::current_exe().unwrap(), true);
            asks.until(Stays::Leaves).await;
            host.over();
        } else {
            host.kill();
            let then = SystemTime::now() - Duration::from_secs(61 * 60);
            let alive = std::fs::File::options().write(true).open(folder.path().join("alive")).unwrap();
            alive.set_modified(then).unwrap();
        }
        host.start_again();
        w.until("the host again", |w| w.starts.len() > starts).await;
        w.ended(thing, 1).await;
        w.wait(500).await;
        assert_eq!((w.ends(thing), w.busy(thing)), (vec![Why::CutOff], false), "quit: {quit}");
        assert_eq!((by_itself(&w, thing).len(), times_told(folder.path(), "say started")), (0, 1), "quit: {quit}");
        assert_eq!(&*w.thing(thing).line, "Cut off in the middle.", "quit: {quit}");
    }
}

/// What it did a moment before may be done: a letter that goes out twice is worse than one that waits.
#[tokio::test]
async fn it_hears_which_step_had_no_answer_and_that_it_is_to_look_first() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "send the letter").await;
    let mut p = programs.next().await;
    let _key = p.begin().await;
    let run = |target: &str, state| Call { tool: Tool::Run, target: target.into(), state, ..Call::default() };
    p.tell(Event::Call { part: "one".into(), call: run("ls letters", CallState::Done) }).await;
    p.tell(Event::Call { part: "two".into(), call: run("send letters/one.txt", CallState::Running) }).await;
    w.until("both", |w| w.all(thing).filter(|i| matches!(i.body, Body::Call(_))).count() == 2).await;
    drop(w);
    drop(host);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    let mut p = programs.next().await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("nobody told it") };
    assert!(text.starts_with(GOES_ON), "{text}");
    assert!(text.contains("send letters/one.txt") && !text.contains("ls letters"), "{text}");
    assert!(text.contains("Look what is done already before you do any of it again"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    assert!(programs.none());
}

#[tokio::test]
async fn cut_off_while_words_stream_it_keeps_them_and_goes_on_before_what_waits() {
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
    // What waited was written for after this turn. That goes on, and then it is its turn.
    w.ended(thing, 3).await;
    assert_eq!((w.sent(item), w.ends(thing)), (Some(Sent::Taken), vec![Why::CutOff, Why::Done, Why::Done]));
    let kept = w.words(thing)[0].to_string();
    // Not a letter that a window has shown is missing.
    assert!(seen.len() > 60 && kept.starts_with(&seen), "{kept}\n{seen}");
    w.assert_closed(thing);
    assert_eq!(w.sent(waits), Some(Sent::Taken));
    assert_eq!(w.words(thing), [kept.as_str(), "I went on", "and push it"]);
    assert_eq!((times_told(folder.path(), "run make"), times_told(folder.path(), "say and push")), (1, 1));

    let again = w.say(thing, "say here again").await;
    w.ended(thing, 4).await;
    assert_eq!(w.sent(again), Some(Sent::Taken));
    assert_eq!(times_told(folder.path(), "say here again"), 1);
    assert!(told(folder.path()).iter().any(|l| l.starts_with("start fine resume=Some(\"talk-1\")")));
}

#[tokio::test]
async fn cut_off_while_a_question_waits_it_stands_there_again_and_only_its_answer_goes_on() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.ok(Act::Rights(Rights::Asks)).await;
    w.say(thing, "ask rm -rf /").await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    let ask = w.asks(thing)[0].id;
    kill(&mut host, &mut w).await;
    // The program that asked is gone, and the person may still answer it: once, where it stood.
    w.until("its end", |w| w.ends(thing) == [Why::CutOff]).await;
    assert_eq!((w.asks(thing).len(), &w.asks(thing)[0].state), (1, &AskState::Open));
    w.until("the row", |w| w.thing(thing).mark == Mark::Asks).await;
    w.wait(500).await;
    assert!(by_itself(&w, thing).is_empty(), "it goes on without an answer");
    // It stays through one more engine, and still nobody has said anything to the agent.
    kill(&mut host, &mut w).await;
    w.wait(500).await;
    assert_eq!((w.asks(thing).len(), w.asks(thing)[0].state.clone()), (1, AskState::Open));
    assert!(!told(folder.path()).iter().any(|l| l.starts_with("answer")));
    w.ok(Act::Answer { ask, answer: Answer::Deny }).await;
    w.ended(thing, 2).await;
    assert_eq!(w.no(Act::Answer { ask, answer: Answer::Allow }).await, NoCode::Late);
    let said = told(folder.path()).into_iter().rfind(|l| l.starts_with("say ")).unwrap();
    assert!(said.contains("rm -rf /") && said.contains("My answer: No") && said.contains(GOES_ON), "{said}");
}

/// A yes that came after the end of the engine is one for what stood there, once, and for nothing else.
#[tokio::test]
async fn a_yes_to_a_question_that_stands_there_again_counts_once_for_just_that() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "send it").await;
    let may = |key: &str, target: &str| Event::Ask {
        key: key.into(),
        kind: AskKind::Permission { tool: Tool::Run, target: target.into(), always: false },
        text: "May I run this?".into(),
        why: String::new(),
        wants: Wants::Leave,
        helper: None,
        site: None,
    };
    let mut p = programs.next().await;
    let _key = p.begin().await;
    p.tell(may("1", "send letters/one.txt")).await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    drop(w);
    drop(host);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("its end", |w| w.ends(thing) == [Why::CutOff]).await;
    w.wait(300).await;
    assert!(programs.none(), "it goes on without an answer");
    w.ok(Act::Answer { ask: w.asks(thing)[0].id, answer: Answer::Allow }).await;
    let mut p = programs.next().await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("nobody told it") };
    assert!(text.contains("send letters/one.txt") && text.contains("My answer: Yes"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    // Another one is asked, the very same is not, and a second time it is.
    p.tell(may("1", "send letters/two.txt")).await;
    w.until("another question", |w| w.asks(thing).len() == 2).await;
    p.tell(may("2", "send letters/one.txt")).await;
    assert_eq!(p.hear().await, Tell::Answer { key: "2".into(), answer: Answer::Allow });
    p.tell(may("3", "send letters/one.txt")).await;
    w.until("the third question", |w| w.asks(thing).len() == 3).await;
}

/// The same with a question that it asked with Nova's own tool and waited for: it was never the program's own.
#[tokio::test]
async fn a_question_of_nova_that_it_waited_for_stays_and_only_its_answer_goes_on() {
    let (folder, mut host, mut w, thing) = desk().await;
    let ask = serde_json::json!({"question": "Which colour?", "answers": ["Red", "Blue"]});
    w.say(thing, &format!("tool ask {ask}\nsay Painted")).await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    let waits = w.say(thing, "say and then the roof").await;
    kill(&mut host, &mut w).await;
    w.until("its end", |w| w.ends(thing) == [Why::CutOff]).await;
    w.wait(500).await;
    assert_eq!((w.asks(thing).len(), &w.asks(thing)[0].state), (1, &AskState::Open));
    assert_eq!((&w.thing(thing).mark, by_itself(&w, thing).len()), (&Mark::Asks, 0), "it goes on without an answer");
    assert_eq!(w.sent(waits), Some(Sent::NotSent));
    w.ok(Act::Answer { ask: w.asks(thing)[0].id, answer: Answer::Picked(vec![0]) }).await;
    w.until("it hears it", |_| times_told(folder.path(), "You asked: Which colour? / My answer: Red") == 1).await;
    let said = told(folder.path()).into_iter().rfind(|l| l.starts_with("say You asked")).unwrap();
    assert!(said.contains(GOES_ON) && said.contains("Look what is done already"), "{said}");
    // And what waited behind that turn goes behind the answer, without a press.
    w.ended(thing, 3).await;
    assert_eq!((w.sent(waits), w.words(thing).last()), (Some(Sent::Taken), Some(&"and then the roof")));
}

/// A session and the one that it started were both at work. Each has its own way on, and neither goes both.
#[tokio::test]
async fn a_session_and_its_helper_go_on_once_each() {
    let (folder, mut host, mut w, thing) = desk().await;
    let start = serde_json::json!({"words": "say Counting\nwait", "name": "Helper"});
    w.say(thing, &format!("tool start {start}\nwait")).await;
    w.until("the helper", |w| w.things.values().any(|it| it.from == Some(thing) && it.name == "Helper")).await;
    let helper = w.things.values().find(|it| it.from == Some(thing)).unwrap().id;
    w.look_at(helper).await;
    w.until("its words", |w| w.words(helper) == ["Counting"]).await;
    kill(&mut host, &mut w).await;
    w.until("both", |w| [helper, thing].iter().all(|it| w.ends(*it).len() > 1 && !w.busy(*it))).await;
    w.wait(500).await;
    assert_eq!((w.ends(helper), w.words(helper)), (vec![Why::CutOff, Why::Done], vec!["Counting", "I went on"]));
    // What came of its helper it hears after that, or already with it.
    let heard = by_itself(&w, thing);
    assert_eq!(heard.iter().filter(|it| it.starts_with(GOES_ON)).count(), 1, "{heard:?}");
    assert_eq!(heard.iter().filter(|it| it.contains("I went on")).count(), 1, "{heard:?}");
    assert_eq!((w.ends(thing)[0].clone(), w.ends(thing).len()), (Why::CutOff, 1 + heard.len()));
    assert_eq!(times_told(folder.path(), GOES_ON), 1);
}

#[tokio::test]
async fn cut_off_right_before_the_end_everything_said_is_there() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say first\nsay all of it is done\nwait").await;
    w.until("the words", |w| w.words(thing).len() == 2).await;
    kill(&mut host, &mut w).await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["first", "all of it is done", "I went on"]);
    assert_eq!((w.ends(thing), times_told(folder.path(), "say first")), (vec![Why::CutOff, Why::Done], 1));
    w.assert_closed(thing);
}

/// It woke by itself while the message was on its way, so nobody can know whether it got there.
#[tokio::test]
async fn killed_in_a_turn_of_its_own_the_message_on_its_way_goes_along() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say asleep\nsleep 200\nwake 60000").await;
    let second = w.say(thing, "say second").await;
    let third = w.say(thing, "say third").await;
    w.until("its own turn", |w| w.words(thing).contains(&"I am back by myself")).await;
    w.until("the message is on its way", |w| w.sent(second) == Some(Sent::Starting)).await;
    kill(&mut host, &mut w).await;
    w.ended(thing, 4).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::CutOff, Why::Done, Why::Done]);
    assert_eq!([second, third].map(|i| w.sent(i).unwrap()), [Sent::Taken, Sent::Taken]);
    w.assert_closed(thing);
    let heard = by_itself(&w, thing);
    assert!(heard.len() == 1 && heard[0].contains("it may not have reached you:\nsay second"), "{heard:?}");
    assert_eq!((times_told(folder.path(), "say second"), times_told(folder.path(), "say third")), (0, 1));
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
        // It was on its way as the engine ended, and went along with what Nova said about that.
        let along = by_itself(&w, thing).iter().filter(|it| it.contains(text.as_str())).count();
        *ways.entry(format!("{sent:?}, told {times}, went along {along}")).or_insert(0) += 1;
        assert!(along <= 1, "{text}");
        match sent {
            Sent::Taken => assert!(times == 1 || times == 0 && along == 1, "{text}: {times} and {along}"),
            Sent::Unsure => assert!(times <= 1, "{text}"),
            Sent::NotSent => assert_eq!(times, 0, "{text}"),
            other => panic!("{text} ended as {other:?}"),
        }
    }
    println!("{ways:?}");
}

/// What a window was told is on the disk. So whoever looks for it finds it at once, however far it was on its way into the index:
/// ten of these fill a page of that.
#[tokio::test]
async fn killed_at_any_moment_what_was_told_is_found_at_once() {
    let (folder, mut host, mut w, _) = desk().await;
    let mut waited = vec![];
    for round in 0..12 {
        let thing = w.thread().await;
        let steps: String = (0..20).map(|n| format!("\nsay quartz{round}x{n}z {}", "and so on ".repeat(40))).collect();
        // The session is called like the first line, and a name is found before what was said.
        w.say(thing, &format!("say Begun{steps}")).await;
        let told = |w: &Window| {
            let answer = |it: &Item| match &it.body {
                Body::Words { text, done: true } if text != "Begun" => {
                    Some((it.id, text.split(' ').next()?.to_owned()))
                }
                _ => None,
            };
            w.all(thing).filter_map(answer).collect::<Vec<_>>()
        };
        w.until("some answers", |w| told(w).len() > round).await;
        let told = told(&w);
        host.kill();
        waited.push(wait_for_the_index(folder.path()));
        host.start_again();
        let mut later = Window::open(folder.path());
        for (id, word) in told {
            later.got.clear();
            later.send(Up::Get { id: 1, get: Get::Find { text: word.clone(), count: 9 } });
            later.until("an answer", |w| !w.got.is_empty()).await;
            let Got::Find(found) = &later.got[0] else { panic!("{:?}", later.got) };
            let found: Vec<_> = found.iter().map(|it| (it.thing, it.item)).collect();
            assert_eq!(found, [(thing, Some(id))], "{word} of {waited:?}");
        }
    }
    assert!(waited.iter().any(|it| *it > 0), "nothing ever waited");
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

/// The watch of a program that the engine before had started is still at it. Until that program is gone nothing goes on, else
/// two would work in the same talk.
#[cfg(unix)]
#[tokio::test]
async fn nothing_goes_on_before_the_programs_of_the_engine_before_are_gone() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say Begun\nwait").await;
    w.until("it works", |w| w.words(thing) == ["Begun"]).await;
    host.kill();
    let mut watch = std::process::Command::new("/bin/sh")
        .args(["-c", "sleep 1; true", "nova-watch", "1", &thing.to_string()])
        .spawn()
        .unwrap();
    host.start_again();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while times_told(folder.path(), GOES_ON) == 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(watch.try_wait().unwrap().is_some(), "two at once");
    assert_eq!(times_told(folder.path(), GOES_ON), 1);
}

/// Whoever said stop finds nothing at work again: not when the engine ends before the program has stopped, not when the stop
/// comes to the next engine, and not at a question that stands there again.
#[tokio::test]
async fn after_a_stop_nothing_goes_on_whichever_engine_heard_it() {
    for wait in 0..8 {
        let (folder, mut host, mut w, thing) = desk().await;
        w.say(thing, "say Begun\nwait").await;
        w.until("it works", |w| w.words(thing) == ["Begun"]).await;
        w.ok(Act::Stop { thing }).await;
        sleep(Duration::from_millis(wait)).await;
        kill(&mut host, &mut w).await;
        w.until("its end", |w| !w.ends(thing).is_empty() && !w.busy(thing)).await;
        w.wait(200).await;
        assert_eq!((w.ends(thing), times_told(folder.path(), GOES_ON)), (vec![Why::Stopped], 0), "after {wait} ms");
    }

    let (folder, mut host, mut w, thing) = desk().await;
    std::fs::write(folder.path().join("goes-on"), "say I look\nwait").unwrap();
    w.say(thing, "say Begun\nwait").await;
    w.until("it works", |w| w.words(thing) == ["Begun"]).await;
    let waits = w.say(thing, "say and then the roof").await;
    kill(&mut host, &mut w).await;
    w.ok(Act::Stop { thing }).await;
    w.until("its end", |w| w.ends(thing).len() == 2 && !w.busy(thing)).await;
    kill(&mut host, &mut w).await;
    w.wait(500).await;
    assert_eq!(w.ends(thing), [Why::CutOff, Why::Stopped]);
    assert_eq!((w.sent(waits), times_told(folder.path(), "say and then")), (Some(Sent::NotSent), 0));
    assert!(times_told(folder.path(), GOES_ON) <= 1 && !w.busy(thing));

    let (folder, mut host, mut w, thing) = desk().await;
    w.ok(Act::Rights(Rights::Asks)).await;
    w.say(thing, "ask npm publish\nsay Published").await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    let waits = w.say(thing, "say and then the roof").await;
    kill(&mut host, &mut w).await;
    w.until("its end", |w| w.ends(thing) == [Why::CutOff]).await;
    w.ok(Act::Stop { thing }).await;
    w.until("no question", |w| w.asks(thing)[0].state != AskState::Open && !w.busy(thing)).await;
    kill(&mut host, &mut w).await;
    w.wait(500).await;
    assert_eq!((w.ends(thing), w.sent(waits)), (vec![Why::CutOff], Some(Sent::NotSent)));
    assert_eq!(told(folder.path()).iter().filter(|it| it.starts_with("say ")).count(), 1);
    // What the person writes next is no answer to that question, and is told what was cut off.
    w.say(thing, "say hello").await;
    w.ended(thing, 2).await;
    assert_eq!(times_told(folder.path(), "say hello"), 1);
}

/// The person saw it at work and pressed Stop as the engine ended. What goes on by itself is still what they saw.
#[tokio::test]
async fn a_stop_from_before_ends_what_goes_on_by_itself() {
    let (folder, mut host, mut w, thing) = desk().await;
    std::fs::write(folder.path().join("goes-on"), "say Again at it\nwait").unwrap();
    w.say(thing, "say started\nwait").await;
    w.until("its words", |w| w.words(thing) == ["started"]).await;
    let saw = w.thing(thing).clone();
    kill(&mut host, &mut w).await;
    w.until("it goes on", |w| w.busy(thing) && w.words(thing) == ["started", "Again at it"]).await;
    assert!(saw.task > 0 && w.thing(thing).task == saw.task, "it is the same work");
    w.ok(saw.halt(false)).await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Stopped));
}

/// It rested and waited for a command, and that ended with the engine. What it does without it is the same work too.
#[tokio::test]
async fn a_stop_from_before_ends_what_goes_on_without_its_command() {
    let (folder, mut host, mut w, thing) = desk().await;
    std::fs::write(folder.path().join("left"), "say It is gone ;; wait\n").unwrap();
    let command = if cfg!(windows) { "$ ping -n 300 127.0.0.1 >nul" } else { "$ sleep 300" };
    w.say(thing, &format!("tool open {}", serde_json::json!({"what": command, "wake": true}))).await;
    w.ended(thing, 1).await;
    w.until("it waits for the command", |w| !w.busy(thing) && !w.thing(thing).commands.is_empty()).await;
    let saw = w.thing(thing).clone();
    kill(&mut host, &mut w).await;
    w.until("it goes on", |w| w.busy(thing) && w.words(thing).contains(&"It is gone")).await;
    assert!(saw.task > 0 && w.thing(thing).task == saw.task, "it is the same work");
    w.ok(saw.halt(false)).await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Stopped));
}
