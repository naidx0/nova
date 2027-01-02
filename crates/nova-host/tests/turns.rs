//! What a person sees when agents work, and when they do not.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use std::time::Duration;

async fn desk() -> (tempfile::TempDir, Engine, Window, ThingId) {
    at(Engine::start).await
}

/// With a host that does not wait long for its agent.
async fn quick() -> (tempfile::TempDir, Engine, Window, ThingId) {
    at(Engine::quick).await
}

async fn at(start: fn(&std::path::Path) -> Engine) -> (tempfile::TempDir, Engine, Window, ThingId) {
    let folder = tempfile::tempdir().unwrap();
    let host = start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.thread().await;
    (folder, host, window, thing)
}

#[tokio::test]
async fn a_message_is_answered_and_the_list_says_so() {
    let (folder, _host, mut w, thing) = desk().await;
    let text = "# Make the button *blue* please, and also look at everything around it\nthink Hm.\nran cargo test\nsay All **blue** now.\nmore  Really.";
    let item = w.say(thing, text).await;
    assert_eq!(w.sent(item), Some(Sent::Waiting));
    w.ended(thing, 1).await;

    assert_eq!(w.sent(item), Some(Sent::Taken));
    assert_eq!(w.words(thing).last(), Some(&"All **blue** now. Really."));
    assert_eq!(w.ends(thing), [Why::Done]);
    let row = w.thing(thing).clone();
    // Plain words both: the signs are only for the talk, which draws them.
    assert_eq!(row.name, "Make the button blue");
    assert_eq!((row.line.as_str(), row.mark), ("All blue now. Really.", Mark::Fresh));
    w.assert_closed(thing);
    assert_eq!(times_told(folder.path(), "# Make"), 1);

    w.ok(Act::Seen { id: thing }).await;
    assert_eq!(w.thing(thing).mark, Mark::Seen);
    // A name the person gave stays.
    w.ok(Act::Rename { id: thing, name: "Blue".into() }).await;
    w.say(thing, "say Fine.").await;
    w.ended(thing, 2).await;
    assert_eq!(w.thing(thing).name, "Blue");
    // The same program went on; it was not started again.
    assert_eq!(told(folder.path()).iter().filter(|l| l.starts_with("start")).count(), 1);
}

/// Claude Code tells first that it thinks this, and then that it said it to the person.
#[tokio::test]
async fn what_it_says_between_two_steps_stands_as_its_words() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = desk::puppet::Puppet::new("a", Duration::ZERO);
    let host = desk::puppet::Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(desk::puppet::pick_of("a")).await;
    w.say(thing, "What are we working on?").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let thinks = |part: &str, more: &str| nova_agents::Event::Thought { part: part.into(), more: more.into() };
    p.tell(thinks("1", "They ask what we do.")).await;
    p.tell(thinks("2", "We work on ")).await;
    p.tell(thinks("2", "the till.")).await;
    p.tell(nova_agents::Event::Says("2".into())).await;
    // It never thought that, and nothing comes of it.
    p.tell(nova_agents::Event::Says("9".into())).await;
    p.tell(thinks("3", "Now the tests.")).await;
    let says = |w: &Window| {
        let of = |it: &Item| match &it.body {
            Body::Thought { text, took } => Some(format!("thought {text}{}", if took.is_none() { ".." } else { "" })),
            Body::Words { text, done } => Some(format!("{text}{}", if *done { "" } else { ".." })),
            _ => None,
        };
        w.all(thing).filter_map(of).collect::<Vec<_>>()
    };
    let at_work = ["thought They ask what we do.", "We work on the till.", "thought Now the tests..."];
    w.until("its words", |w| says(w) == at_work).await;
    p.words("4", "Done.").await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let all = ["thought They ask what we do.", "We work on the till.", "thought Now the tests.", "Done."];
    assert_eq!(says(&w), all);
    // It is so in the file too.
    drop(host);
    let _host = desk::puppet::Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    assert_eq!(says(&w), all);
}

#[tokio::test]
async fn while_it_works_the_list_says_what_it_does() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "plan look, change, check\nrun cargo test --workspace\nwait").await;
    w.until("a running command", |w| w.thing(thing).line.contains("cargo test")).await;
    assert_eq!(w.thing(thing).mark, Mark::Working { work: Work::Run });
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 1).await;
    assert_eq!(w.ends(thing), [Why::Stopped]);
    // The person did that. It is no error, and nothing new for them to look at.
    assert_eq!((w.thing(thing).mark, &*w.thing(thing).line), (Mark::Seen, "Stopped"));
    // The command did not end by itself, and says so.
    assert!(w.all(thing).any(|i| matches!(&i.body, Body::Call(c) if c.state == CallState::CutOff)));
    w.assert_closed(thing);
    assert_eq!(w.no(Act::Stop { thing }).await, NoCode::Late);
}

#[tokio::test]
async fn messages_wait_their_turn_and_can_be_taken_back() {
    let (folder, _host, mut w, thing) = desk().await;
    w.say(thing, "say one\nsleep 300").await;
    let two = w.say(thing, "say two").await;
    let never = w.say(thing, "say never").await;
    let three = w.say(thing, "say three").await;
    w.ok(Act::TakeBack { item: never }).await;
    w.ended(thing, 3).await;
    assert_eq!(w.words(thing), ["one", "two", "three"]);
    assert_eq!([two, never, three].map(|i| w.sent(i).unwrap()), [Sent::Taken, Sent::TakenBack, Sent::Taken]);
    assert_eq!(times_told(folder.path(), "say never"), 0);
    assert_eq!(w.no(Act::TakeBack { item: two }).await, NoCode::Late);
    assert_eq!(w.no(Act::SendAgain { item: two }).await, NoCode::Late);
}

#[tokio::test]
async fn words_go_into_the_running_turn_when_asked() {
    let (folder, _host, mut w, thing) = desk().await;
    w.say(thing, "say one\nsleep 400").await;
    w.until("the first word", |w| w.words(thing) == ["one"]).await;
    let (now, act) = say_now(thing, "and this");
    w.ok(act).await;
    w.ended(thing, 1).await;
    assert_eq!(w.words(thing), ["one", "And: and this"]);
    assert_eq!(w.sent(now), Some(Sent::Taken));
    assert_eq!(told(folder.path()).iter().filter(|l| l.contains("and this")).count(), 1);
    // With nothing running it is a message like any other.
    let (later, act) = say_now(thing, "say alone");
    w.ok(act).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(later), w.words(thing).last()), (Some(Sent::Taken), Some(&"alone")));
}

/// Sends these for the running turn while the program of the first still starts. It starts for good with `starts`.
async fn quickly<const N: usize>(
    folder: &std::path::Path,
    w: &mut Window,
    thing: ThingId,
    all: [&str; N],
) -> [ItemId; N] {
    w.ok(Act::Pick { id: thing, pick: desk::pick("slow") }).await;
    let all = all.map(|text| say_now(thing, text));
    let ids = all.each_ref().map(|it| it.0);
    for (n, (_, act)) in all.into_iter().enumerate() {
        w.ok(act).await;
        if n == 0 {
            w.until("a program that starts", |_| told(folder).iter().any(|l| l.starts_with("start slow"))).await;
        }
    }
    ids
}

fn starts(folder: &std::path::Path) {
    std::fs::write(folder.join("go"), "").unwrap();
}

#[tokio::test]
async fn words_that_come_while_its_program_starts_go_into_the_turn_that_begins() {
    let (folder, _host, mut w, thing) = desk().await;
    let all = quickly(folder.path(), &mut w, thing, ["say one\nsleep 400", "second", "third"]).await;
    // For the end of the turn, and for another one: they wait for that.
    let later = w.say(thing, "say later").await;
    let (other, mut act) = say_now(thing, "say other");
    if let Act::Say { pick, .. } = &mut act {
        *pick = Some(desk::pick("fine"));
    }
    w.ok(act).await;
    starts(folder.path());
    w.ended(thing, 3).await;
    assert_eq!(w.words(thing), ["one", "And: second", "And: third", "later", "other"]);
    assert!(all.into_iter().chain([later, other]).all(|it| w.sent(it) == Some(Sent::Taken)));
}

#[tokio::test]
async fn words_taken_back_while_its_program_starts_never_reach_it() {
    let (folder, _host, mut w, thing) = desk().await;
    let [_, never, _] = quickly(folder.path(), &mut w, thing, ["say one\nsleep 400", "zebra", "third"]).await;
    w.ok(Act::TakeBack { item: never }).await;
    starts(folder.path());
    w.ended(thing, 1).await;
    assert_eq!((w.words(thing), w.sent(never)), (vec!["one", "And: third"], Some(Sent::TakenBack)));
    // A word that is not in what every agent is told of Nova.
    assert!(!told(folder.path()).iter().any(|l| l.contains("zebra")));
}

/// The first is opened to be changed before anybody read it. The others wait behind it, and go into its answer all the same.
#[tokio::test]
async fn words_behind_one_that_is_changed_while_its_program_starts_go_into_its_turn() {
    use waiting::{DoWaiting, Words};
    for changed in [true, false] {
        let (folder, _host, mut w, thing) = desk().await;
        let all = quickly(folder.path(), &mut w, thing, ["say one\nsleep 400", "second", "third"]).await;
        let (item, by) = (all[0], uuid::Uuid::from_u128(1));
        let words = |text: &str| Words { text: text.into(), ..Words::default() };
        let hold = DoWaiting::Hold { item, by, draft: words("say one\nsleep 400") };
        w.ok(Act::Waiting { thing, does: hold }).await;
        starts(folder.path());
        w.until("nobody works on it", |w| !w.busy(thing)).await;
        // One that comes meanwhile stands behind them.
        let (last, act) = say_now(thing, "last");
        w.ok(act).await;
        w.wait(500).await;
        assert!(w.words(thing).is_empty() && all.iter().chain([&last]).all(|it| w.sent(*it) == Some(Sent::Waiting)));
        let does = if changed {
            DoWaiting::Keep { item, by, words: words("say another\nsleep 400") }
        } else {
            DoWaiting::LetGo { item, by }
        };
        w.ok(Act::Waiting { thing, does }).await;
        w.ended(thing, 1).await;
        let begins = if changed { "another" } else { "one" };
        assert_eq!(w.words(thing), [begins, "And: second", "And: third", "And: last"]);
    }
}

#[tokio::test]
async fn after_a_start_that_was_let_go_each_message_goes_out_once_and_in_order() {
    // The first is taken back, so the second begins, and the third goes into its turn.
    let (folder, _host, mut w, thing) = desk().await;
    let [first, ..] = quickly(folder.path(), &mut w, thing, ["say first", "say two\nsleep 400", "third"]).await;
    w.ok(Act::TakeBack { item: first }).await;
    starts(folder.path());
    w.ended(thing, 1).await;
    assert_eq!(w.words(thing), ["two", "And: third"]);

    // All of it is stopped, and sent again.
    let (folder, _host, mut w, thing) = desk().await;
    let all = quickly(folder.path(), &mut w, thing, ["say one\nsleep 400", "say two", "say three"]).await;
    w.ok(Act::Stop { thing }).await;
    w.until("nothing that waits", |w| all.iter().all(|it| w.sent(*it) == Some(Sent::NotSent))).await;
    for item in all {
        w.ok(Act::SendAgain { item }).await;
    }
    starts(folder.path());
    w.ended(thing, 3).await;
    assert_eq!(w.words(thing), ["one", "two", "three"]);
    assert_eq!(["say one", "say two", "say three"].map(|it| times_told(folder.path(), it)), [1; 3]);
}

/// "Send now" stops what runs for a message that cannot go into it, and so it does when it was pressed a moment earlier.
#[tokio::test]
async fn what_is_to_be_sent_now_while_a_program_starts_stops_the_turn_that_cannot_take_it() {
    let (folder, _host, mut w, thing) = desk().await;
    quickly(folder.path(), &mut w, thing, ["say one\nwait"]).await;
    let (other, act) = say(thing, "say other");
    let Act::Say { thing, item, text, files, how, .. } = act else { panic!() };
    w.ok(Act::Say { thing, item, text, files, how, pick: Some(desk::pick("fine")), chosen: vec![], by_hand: vec![] })
        .await;
    w.ok(Act::SendNow { item: other }).await;
    starts(folder.path());
    w.until("the other answers", |w| w.words(thing).last() == Some(&"other")).await;
    w.until("it rests", |w| !w.busy(thing)).await;
    assert_eq!(w.sent(other), Some(Sent::Taken));
    assert_eq!(times_told(folder.path(), "say other"), 1);
}

/// The program is started only to make its memory shorter, and what is said meanwhile is no part of that.
#[tokio::test]
async fn words_that_come_while_a_program_starts_to_shorten_its_memory_go_into_the_turn_after_it() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.ok(Act::Pick { id: thing, pick: desk::pick("slow") }).await;
    starts(folder.path());
    w.say(thing, "full 50\nsay before").await;
    w.ended(thing, 1).await;
    std::fs::remove_file(folder.path().join("go")).unwrap();
    host.kill_and_start();
    w.ok(Act::Shorten { thing }).await;
    let begun = || told(folder.path()).iter().filter(|l| l.starts_with("start slow")).count();
    w.until("a program that starts again", |_| begun() == 2).await;
    for text in ["say one\nsleep 400", "second", "third"] {
        w.ok(say_now(thing, text).1).await;
    }
    starts(folder.path());
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["before", "one", "And: second", "And: third"]);
}

/// The program is there and rests, because the first of them is being changed. One that comes then belongs to them too.
#[tokio::test]
async fn words_that_come_while_one_is_changed_and_its_program_is_there_go_into_its_turn() {
    use waiting::{DoWaiting, Words};
    let (folder, mut host, mut w, thing) = desk().await;
    w.ok(Act::Pick { id: thing, pick: desk::pick("slow") }).await;
    starts(folder.path());
    w.say(thing, "full 50\nsay before").await;
    w.ended(thing, 1).await;
    std::fs::remove_file(folder.path().join("go")).unwrap();
    host.kill_and_start();
    w.ok(Act::Shorten { thing }).await;
    let begun = || told(folder.path()).iter().filter(|l| l.starts_with("start slow")).count();
    w.until("a program that starts again", |_| begun() == 2).await;
    let (item, act) = say_now(thing, "say one\nsleep 400");
    w.ok(act).await;
    w.ok(say_now(thing, "second").1).await;
    let by = uuid::Uuid::from_u128(1);
    let draft = Words { text: "say one\nsleep 400".into(), ..Words::default() };
    w.ok(Act::Waiting { thing, does: DoWaiting::Hold { item, by, draft } }).await;
    starts(folder.path());
    w.until("a shorter memory", |w| w.thing(thing).fill.is_some_and(|it| it.shortened == 1) && !w.busy(thing)).await;
    let (last, act) = say_now(thing, "last");
    w.ok(act).await;
    w.wait(100).await;
    assert_eq!(w.sent(last), Some(Sent::Waiting));
    w.ok(Act::Waiting { thing, does: DoWaiting::LetGo { item, by } }).await;
    w.until("all of them are read", |w| !w.busy(thing) && w.sent(last) == Some(Sent::Taken)).await;
    assert_eq!((w.words(thing), w.ends(thing).len()), (vec!["before", "one", "And: second", "And: last"], 2));
}

/// Claude Code calls it failed, and with the stop of a run it is one that was cut off. To the person both read as if it had
/// run.
#[tokio::test]
async fn what_the_person_did_not_allow_never_ran_whatever_its_program_says() {
    let (_folder, _host, mut w, thing) = quick().await;
    w.ok(Act::Rights(Rights::Asks)).await;
    for (n, answer, state) in [(1, Answer::Deny, CallState::Refused), (2, Answer::Allow, CallState::Done)] {
        w.say(thing, "run rm -r old\nask rm -r old\nran rm -r old").await;
        w.until("a question", |w| w.asks(thing).len() == n && w.thing(thing).mark == Mark::Asks).await;
        w.ok(Act::Answer { ask: w.asks(thing)[n - 1].id, answer }).await;
        w.ended(thing, n).await;
        let calls: Vec<_> =
            w.all(thing).filter_map(|i| if let Body::Call(call) = &i.body { Some(call.state) } else { None }).collect();
        assert_eq!((calls.len(), calls[n - 1]), (n, state));
    }
}

#[tokio::test]
async fn a_question_waits_for_its_own_answer_and_takes_no_other() {
    let (folder, _host, mut w, thing) = quick().await;
    w.ok(Act::Rights(Rights::Asks)).await;
    w.say(thing, "ask rm -rf target\nchoose red, green\nsay done").await;
    w.until("a question", |w| w.asks(thing).len() == 1 && w.thing(thing).mark == Mark::Asks).await;
    let first = w.asks(thing)[0].id;
    // Longer than an agent may be silent: a person may take their time.
    w.wait(700).await;
    assert!(w.busy(thing));

    // Typing "Allow" in the chat allows nothing.
    let typed = w.say(thing, "Allow").await;
    assert_eq!(w.no(Act::Answer { ask: AskId::new(), answer: Answer::Allow }).await, NoCode::Late);
    for wrong in [Answer::Words("Allow".into()), Answer::Picked(vec![0])] {
        assert_eq!(w.no(Act::Answer { ask: first, answer: wrong }).await, NoCode::Invalid);
    }
    assert!(!told(folder.path()).iter().any(|l| l.starts_with("answer")));

    w.ok(Act::Answer { ask: first, answer: Answer::Deny }).await;
    w.until("the next question", |w| w.asks(thing).len() == 2).await;
    let second = w.asks(thing)[1].id;
    // Twice, and to a question that is over: refused, and the open one is not touched.
    assert_eq!(w.no(Act::Answer { ask: first, answer: Answer::Allow }).await, NoCode::Late);
    for wrong in [Answer::Allow, Answer::Picked(vec![2]), Answer::Picked(vec![]), Answer::Picked(vec![0, 1])] {
        assert_eq!(w.no(Act::Answer { ask: second, answer: wrong }).await, NoCode::Invalid);
    }
    assert_eq!(w.asks(thing)[1].state, AskState::Open);
    w.ok(Act::Answer { ask: second, answer: Answer::Picked(vec![1]) }).await;
    w.until("both turns", |w| w.sent(typed) == Some(Sent::Taken) && w.ends(thing).len() == 2).await;
    assert_eq!(w.words(thing)[..3], ["Heard Deny", "Heard Picked([1])", "done"]);
    let answers: Vec<_> = told(folder.path()).into_iter().filter(|l| l.starts_with("answer")).collect();
    assert_eq!(answers, ["answer ask-1 Deny", "answer ask-3 Picked([1])"]);
}

#[tokio::test]
async fn a_question_is_over_with_its_turn() {
    let (folder, _host, mut w, thing) = quick().await;
    w.ok(Act::Rights(Rights::Asks)).await;
    w.say(thing, "ask format c:").await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    let ask = w.asks(thing)[0].id;
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 1).await;
    assert_eq!(w.asks(thing)[0].state, AskState::Over);
    let late = w.act(Act::Answer { ask, answer: Answer::Allow }).await;
    let Outcome::No(late) = late else { panic!("a late yes counted") };
    // Nothing about the question, only that it is over; the same as for one that never was.
    let Outcome::No(never) = w.act(Act::Answer { ask: AskId::new(), answer: Answer::Allow }).await else { panic!() };
    assert_eq!(late, never);
    assert!(!told(folder.path()).iter().any(|l| l.starts_with("answer")));
}

#[tokio::test]
async fn an_agent_that_dies_leaves_a_thread_that_can_go_on() {
    let (folder, _host, mut w, thing) = quick().await;
    w.say(thing, "say half a sen\nrun make\nsleep 100\ndie").await;
    let waits = w.say(thing, "say and then push").await;
    w.ended(thing, 1).await;
    assert_eq!(w.ends(thing), [Why::CutOff]);
    assert_eq!(w.words(thing), ["half a sen"]);
    w.assert_closed(thing);
    // Written for after a turn that went well. This one did not, so the person decides.
    assert_eq!(w.sent(waits), Some(Sent::NotSent));
    assert_eq!(times_told(folder.path(), "say and then push"), 0);
    w.ok(Act::SendAgain { item: waits }).await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing).last(), Some(&"and then push"));
    // The new program was told where the talk is.
    assert!(told(folder.path()).iter().any(|l| l.starts_with("start fine resume=Some(\"talk-1\")")));
}

/// Whoever sends their own words again, at once, or changed in the box, still typed them.
#[tokio::test]
async fn a_command_that_i_typed_stays_one_however_i_send_it() {
    let (folder, _host, mut w, thing) = desk().await;
    w.say(thing, "say half\nsleep 100\ndie").await;
    let again = w.say(thing, "/share again").await;
    w.ended(thing, 1).await;
    assert_eq!(w.sent(again), Some(Sent::NotSent));
    w.ok(Act::SendAgain { item: again }).await;
    w.ended(thing, 2).await;

    w.say(thing, "say at it\nwait").await;
    w.until("its work", |w| w.words(thing).contains(&"at it")).await;
    let before = w.say(thing, "share").await;
    w.ok(Act::TakeBack { item: before }).await;
    let changed = w.say(thing, "/share changed").await;
    w.ok(Act::SendNow { item: changed }).await;
    w.until("it goes at once", |_| told(folder.path()).iter().any(|it| it.contains("/share changed"))).await;
    w.ok(Act::Stop { thing }).await;
    let all: Vec<_> = told(folder.path()).into_iter().filter(|it| it.contains("/share")).collect();
    assert_eq!(all, ["say /share again", "steer /share changed"]);
}

#[tokio::test]
async fn an_agent_that_stalls_is_ended_and_the_thread_says_so() {
    let (folder, _host, mut w, thing) = quick().await;
    // It never says that it took the message: nobody can know, so it is not sent again by itself.
    let unsure = w.say(thing, "hush").await;
    w.ended(thing, 1).await;
    assert_eq!(w.sent(unsure), Some(Sent::Unsure));
    assert!(matches!(&w.ends(thing)[0], Why::Failed(words) if words.contains("didn't accept")));
    // It says something and then nothing more. It has changed nothing, so it is asked once more, and no third time.
    w.say(thing, "say hello\nwait").await;
    w.ended(thing, 3).await;
    let silent = |why: &Why| matches!(why, Why::Failed(words) if words.contains("No response"));
    assert!(w.ends(thing)[1..].iter().all(silent), "{:?}", w.ends(thing));
    // A command that runs may be silent for long.
    w.say(thing, "run a long build\nsleep 900\nran a long build\nsay built").await;
    w.ended(thing, 4).await;
    assert_eq!(w.ends(thing)[3], Why::Done);
    assert_eq!(times_told(folder.path(), "hush"), 1);
    w.assert_closed(thing);
}

/// Its model gives no answer, and its program says for how long it waits before it asks again. That is no silence.
#[tokio::test]
async fn an_agent_that_says_how_long_it_waits_is_not_ended_for_that() {
    let (_folder, _host, mut w, thing) = quick().await;
    w.say(thing, "say One\nagain 1500 1 10 Overloaded\nsleep 900\nsay Two").await;
    w.ended(thing, 1).await;
    assert_eq!((w.ends(thing), w.words(thing)), (vec![Why::Done], vec!["One", "Two"]));
    // Who says nothing more after that is ended as ever, when it was asked once more.
    w.say(thing, "again 300 1 10 Overloaded\nwait").await;
    w.ended(thing, 3).await;
    assert!(matches!(&w.ends(thing)[2], Why::Failed(words) if words.contains("No response")));
    // After a press on Stop it gets no time for that.
    w.say(thing, "deaf\nsay Three\nsleep 100\nagain 60000 1 10 Overloaded\nwait").await;
    w.until("words", |w| w.words(thing).last() == Some(&"Three")).await;
    let start = std::time::Instant::now();
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 4).await;
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
}

/// Its next step began early. An unused minute of retry time cannot hide a stalled step.
#[tokio::test]
async fn progress_ends_the_extra_time_for_a_retry() {
    let (_folder, _host, mut w, thing) = quick().await;
    w.say(thing, "again 60000 1 10 Overloaded\nthinks\nwait").await;
    w.ended(thing, 2).await;
    assert!(matches!(&w.ends(thing)[1], Why::Failed(words) if words.contains("No response")));
    assert_eq!(w.thing(thing).again, None);
}

#[tokio::test]
async fn an_agent_that_does_not_stop_is_ended() {
    let (_folder, _host, mut w, thing) = quick().await;
    w.say(thing, "deaf\nsay you cannot stop me\ntype 100000").await;
    w.until("words", |w| w.words(thing).last().is_some_and(|t| t.contains("Typing: 1"))).await;
    let start = std::time::Instant::now();
    w.ok(Act::Stop { thing }).await;
    w.until("Stop heard", |w| w.thing(thing).line == "Stopping").await;
    assert!(w.ends(thing).is_empty());
    w.ended(thing, 1).await;
    // It would go on for minutes.
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    assert_eq!(w.ends(thing), [Why::Stopped]);
    w.assert_closed(thing);
    w.say(thing, "say back again").await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing).last(), Some(&"back again"));
}

#[tokio::test]
async fn an_agent_that_does_not_stop_can_be_ended_at_once_and_the_talk_goes_on() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "deaf\nsay you cannot stop me\ntype 100000").await;
    w.until("words", |w| w.words(thing).last().is_some_and(|t| t.contains("Typing: 1"))).await;
    let start = std::time::Instant::now();
    w.ok(Act::Stop { thing }).await;
    w.ok(Act::End { thing }).await;
    w.ended(thing, 1).await;
    // Long before Nova would have done so by itself.
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    assert_eq!(w.ends(thing), [Why::Stopped]);
    assert_eq!(w.no(Act::End { thing }).await, NoCode::Late);
    w.say(thing, "say back again").await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing).last(), Some(&"back again"));
}

#[tokio::test]
async fn an_agent_that_says_everything_twice_is_heard_once() {
    let (folder, _host, mut w, thing) = desk().await;
    let first = w.say(thing, "twice\nran make\nsay once").await;
    let second = w.say(thing, "sleep 100\nsay second").await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::Done]);
    assert_eq!(w.words(thing), ["once", "second"]);
    assert_eq!(w.all(thing).filter(|i| matches!(i.body, Body::Call(_))).count(), 1);
    assert_eq!([first, second].map(|i| w.sent(i).unwrap()), [Sent::Taken; 2]);
    assert_eq!(times_told(folder.path(), "sleep 100"), 1);
}

#[tokio::test]
async fn an_agent_that_floods_is_kept_whole_and_holds_up_nobody() {
    let (_folder, _host, mut w, thing) = desk().await;
    let other = w.thread().await;
    w.say(thing, "flood 3000").await;
    w.until("the flood", |w| !w.words(thing).is_empty()).await;
    let start = std::time::Instant::now();
    w.say(other, "say quick").await;
    w.ended(other, 1).await;
    let took = start.elapsed();
    w.ended(thing, 1).await;
    let words = w.words(thing);
    assert_eq!(words.iter().map(|t| t.len()).sum::<usize>(), "Flood:".len() + 3_000_000);
    assert!(words.iter().all(|t| t.len() <= 300 << 10), "one item got too long");
    assert!(took < Duration::from_secs(5), "another session waited {took:?}");
}

#[tokio::test]
async fn an_agent_that_cannot_start_says_why_and_the_message_can_go_again() {
    let (folder, _host, mut w, thing) = quick().await;
    let with = |thing, model: &str| {
        let item = ItemId::new();
        let (text, files, how) = ("say hello".into(), vec![], How::Next);
        (item, Act::Say { thing, item, text, files, pick: Some(pick(model)), how, chosen: vec![], by_hand: vec![] })
    };
    let (item, act) = with(thing, "broken");
    w.ok(act).await;
    w.ended(thing, 1).await;
    assert_eq!(w.sent(item), Some(Sent::NotSent));
    assert_eq!(w.thing(thing).line, "Pretend is not signed in. Sign in and send it again.");
    assert_eq!(times_told(folder.path(), "say hello"), 0);

    let (slow, act) = with(thing, "slow");
    w.ok(act).await;
    w.ended(thing, 2).await;
    assert_eq!(w.sent(slow), Some(Sent::NotSent));
    assert!(w.thing(thing).line.contains("didn't start"));

    // Nobody there at all.
    let mut nobody = pick("fine");
    nobody.agent = "nobody".into();
    let (text, files, how) = ("hi".into(), vec![], How::Next);
    let act =
        Act::Say { thing, item: ItemId::new(), text, files, pick: Some(nobody), how, chosen: vec![], by_hand: vec![] };
    assert_eq!(w.no(act).await, NoCode::Invalid);
}

#[tokio::test]
async fn an_agent_that_lost_the_talk_is_told_what_was_said() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say the first answer").await;
    w.ended(thing, 1).await;
    host.kill_and_start();
    let (text, files, how) = ("say the second".into(), vec![], How::Next);
    w.ok(Act::Say {
        thing,
        item: ItemId::new(),
        text,
        files,
        pick: Some(pick("lost")),
        how,
        chosen: vec![],
        by_hand: vec![],
    })
    .await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["the first answer", "the second"]);
    let starts: Vec<String> = told(folder.path()).into_iter().filter(|l| l.starts_with("start")).collect();
    let about = |line: &str, start: &str| line.strip_prefix(start).unwrap().parse::<usize>().unwrap();
    // What everybody is told about Nova.
    let nova = about(&starts[0], "start fine resume=None about=");
    // It knew all of it when it had its talk, and got it in words when it had not.
    assert_eq!(about(&starts[1], "start lost resume=Some(\"talk-1\") about="), nova);
    assert!(about(&starts[2], "start lost resume=None about=") > nova + "the first answer".len(), "{starts:?}");
    assert_eq!(times_told(folder.path(), "say the second"), 1);
}

#[tokio::test]
async fn an_agent_that_wakes_by_itself_is_heard() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "say it runs on\nwake").await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["it runs on", "I am back by myself"]);
}

/// It wakes in the very moment the next message goes out: that turn is its own, and every answer stays with its message.
#[tokio::test]
async fn an_agent_that_wakes_as_a_message_goes_out_answers_each_message_in_its_own_turn() {
    let (folder, _host, mut w, thing) = desk().await;
    let first = w.say(thing, "say asleep\nsleep 200\nwake 300").await;
    let second = w.say(thing, "say second").await;
    let third = w.say(thing, "say third").await;
    w.until("its own turn", |w| w.words(thing).contains(&"I am back by myself")).await;
    assert!(matches!(w.sent(second), Some(Sent::Waiting | Sent::Starting)), "{:?}", w.sent(second));
    // With the end of that turn the message is still on its way, not lost and not taken.
    w.until("the end of its own turn", |w| w.ends(thing).len() == 2).await;
    assert_eq!(w.sent(second), Some(Sent::Starting));
    w.ended(thing, 4).await;
    assert_eq!(w.words(thing), ["asleep", "I am back by myself", "second", "third"]);
    let runs = |is: &dyn Fn(&Body) -> bool| w.all(thing).filter(|i| is(&i.body)).map(|i| i.run).collect::<Vec<_>>();
    let (said, words) = (runs(&|b| matches!(b, Body::Said(_))), runs(&|b| matches!(b, Body::Words { .. })));
    assert_eq!(said, [words[0], words[2], words[3]], "an answer belongs to another message");
    assert!(!said.contains(&words[1]) && words[1].is_some());
    assert_eq!(runs(&|b| matches!(b, Body::Ended(_))), words);
    assert_eq!([first, second, third].map(|i| w.sent(i).unwrap()), [Sent::Taken; 3]);
    assert_eq!(["say second", "say third"].map(|t| times_told(folder.path(), t)), [1, 1]);
    w.assert_closed(thing);
}

#[tokio::test]
async fn a_stop_ends_a_turn_of_its_own_and_the_message_behind_it() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "say asleep\nsleep 200\nwake 60000").await;
    let second = w.say(thing, "say second\nwait").await;
    w.until("its own turn", |w| w.words(thing).contains(&"I am back by myself")).await;
    w.until("the message is on its way", |w| w.sent(second) == Some(Sent::Starting)).await;
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 3).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::Stopped, Why::Stopped]);
    w.assert_closed(thing);
    w.say(thing, "say here").await;
    w.ended(thing, 4).await;
    assert_eq!(w.words(thing).last(), Some(&"here"));
}

#[tokio::test]
async fn what_is_deleted_is_gone_also_while_it_runs() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say unforgettable\nwait").await;
    w.until("words", |w| w.words(thing) == ["unforgettable"]).await;
    w.ok(Act::Delete { id: thing }).await;
    assert!(!w.things.contains_key(&thing));
    let (_, act) = say(thing, "still there?");
    assert_eq!(w.no(act).await, NoCode::Missing);
    host.kill_and_start();
    let mut later = Window::open(folder.path());
    later.send(Up::Open { thing, since: None, last: 50 });
    later.send(Up::Get { id: 1, get: Get::Find { text: "unforgettable".into(), count: 9 } });
    later.until("an answer", |w| w.got.len() == 1 && w.items.contains_key(&thing)).await;
    assert_eq!(later.got, [Got::Find(vec![])]);
    assert!(later.items[&thing].is_empty() && !later.things.contains_key(&thing));
}

/// What is said goes into the index together, once there is a page of it. Whoever searches finds the last of it all the same, also
/// when the engine was killed before it was in there.
#[tokio::test]
async fn what_was_said_a_moment_ago_is_found_though_it_waits_for_the_index() {
    let (folder, mut host, mut w, thing) = desk().await;
    let mut waited = vec![];
    for n in 1..=12 {
        w.say(thing, &format!("say number {n}")).await;
        w.ended(thing, n).await;
        waited.push(wait_for_the_index(folder.path()));
    }
    assert!(waited.iter().all(|it| *it < 16) && waited.iter().any(|it| *it > 3), "{waited:?}");
    let found = async |w: &mut Window, text: &str| {
        let had = w.got.len();
        w.send(Up::Get { id: 1, get: Get::Find { text: text.into(), count: 9 } });
        w.until("an answer", |w| w.got.len() > had).await;
        let Some(Got::Find(all)) = w.got.last() else { panic!("{:?}", w.got.last()) };
        all.iter().map(|it| (it.thing, it.around.clone())).collect::<Vec<_>>()
    };
    w.say(thing, "say quicksilver").await;
    w.ended(thing, 13).await;
    assert_eq!(found(&mut w, "quicksilver").await, [(thing, "quicksilver".to_owned())]);
    assert_eq!(wait_for_the_index(folder.path()), 0);
    w.say(thing, "say marzipan").await;
    w.ended(thing, 14).await;
    host.kill_and_start();
    let mut later = Window::open(folder.path());
    assert_eq!(found(&mut later, "marzipan").await, [(thing, "marzipan".to_owned())]);
}

#[tokio::test]
async fn it_answers_what_a_window_asks() {
    let (_folder, _host, mut w, thing) = desk().await;
    for n in 1..=5 {
        w.say(thing, &format!("say number {n}")).await;
    }
    w.ended(thing, 5).await;
    w.send(Up::Get { id: 1, get: Get::Older { thing, before: 4, count: 2, light: false } });
    w.send(Up::Get { id: 2, get: Get::Agents });
    w.until("two answers", |w| w.got.len() == 2).await;
    assert!(
        matches!(&w.got[0], Got::Older { items, older: true } if items.iter().map(|i| i.n).eq([3, 2])),
        "{:?}",
        w.got
    );
    assert!(matches!(&w.got[1], Got::Agents(a) if a[0].name == "pretend" && a[0].can.steer));
}

#[tokio::test]
async fn a_second_host_is_turned_away_and_the_first_goes_on() {
    let (folder, _host, mut w, thing) = desk().await;
    let mut second = program(folder.path()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    for _ in 0..200 {
        if second.try_wait().unwrap().is_some() {
            break;
        }
        w.wait(25).await;
    }
    let ran = second.kill().is_ok() && second.wait().unwrap().success();
    let mut said = String::new();
    std::io::Read::read_to_string(second.stderr.as_mut().unwrap(), &mut said).unwrap();
    assert!(!ran);
    assert_eq!(said.trim(), "Nova is already running for this folder.");
    w.say(thing, "say still here").await;
    w.ended(thing, 1).await;
    assert_eq!(w.words(thing), ["still here"]);
}

#[tokio::test]
async fn typed_and_closed_the_message_still_goes() {
    let (folder, mut host, w, thing) = desk().await;
    let (_, act) = say(thing, "say goodbye");
    let id = ActId::new();
    w.send(Up::Do(Do { id, act }));
    let last = w.close().await;
    assert!(last.contains(&Down::Done { id, outcome: Outcome::Ok }));
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.ended(thing, 1).await;
    // And with the host away at that moment. A turn that ran now would be cut off by that.
    host.kill();
    let (_, act) = say(thing, "say from afar");
    w.send(Up::Do(Do { id: ActId::new(), act }));
    drop(w);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    host.kill_and_start();
    let mut later = Window::open(folder.path());
    later.look_at(thing).await;
    later.until("both answers", |w| w.words(thing) == ["goodbye", "from afar"]).await;
}

#[tokio::test]
async fn the_main_agent_is_always_there_and_stays() {
    let (folder, mut host, mut w, _) = desk().await;
    let nova = w.nova.unwrap();
    let (name, kind) = ("Nova".to_owned(), Kind::Thread { pick: None });
    assert_eq!((&w.thing(nova).name, &w.thing(nova).kind), (&name, &kind));
    let (id, workspace) = (nova, w.workspace().await);
    let acts = [
        Act::Settle { id, settled: true, at: None },
        Act::Delete { id },
        Act::Rename { id, name: "Other".into() },
        Act::Move { id, workspace },
        Act::Group { id, group: Some("Launch".into()) },
        Act::Pin { id, pinned: true },
    ];
    for act in acts {
        assert_eq!(w.no(act).await, NoCode::Invalid);
    }
    // Its computer can have a short name, and nothing else can.
    let other = w.thread().await;
    assert_eq!(w.no(Act::Nick { id: other, nick: "Attic".into() }).await, NoCode::Invalid);
    for (says, is) in [(" The  attic room ", Some("The attic")), ("", None)] {
        w.ok(Act::Nick { id, nick: says.into() }).await;
        assert_eq!(w.thing(nova).nick.as_deref(), is, "at most ten letters");
    }
    // It has a face, and nobody else has one.
    let face = nova_model::Face { color: "blue".into(), shape: "round".into(), at: 5 };
    assert_eq!(w.no(Act::Face { id: other, face: Some(face.clone()) }).await, NoCode::Invalid);
    assert_eq!(
        w.no(Act::Face { id, face: Some(nova_model::Face { color: "x".repeat(400), ..face.clone() }) }).await,
        NoCode::Invalid
    );
    w.ok(Act::Face { id, face: Some(face.clone()) }).await;
    assert_eq!(w.thing(nova).face, Some(face.clone()));
    // Chosen before that one, and told after it.
    w.ok(Act::Face { id, face: Some(nova_model::Face { color: "pink".into(), at: 4, ..face.clone() }) }).await;
    assert_eq!(w.thing(nova).face, Some(face));
    w.ok(Act::Face { id, face: None }).await;
    assert_eq!(w.thing(nova).face, None);
    // After how long it tidies up is chosen in the same way.
    let tidy = |hours, at| nova_model::Tidy { hours, tabs: Some(12), at };
    assert_eq!(w.no(Act::Tidy { id: other, tidy: tidy(6, 5) }).await, NoCode::Invalid);
    assert_eq!(w.no(Act::Tidy { id, tidy: tidy(5, 5) }).await, NoCode::Invalid);
    let tabs = nova_model::Tidy { hours: 24, tabs: Some(5), at: 5 };
    assert_eq!(w.no(Act::Tidy { id, tidy: tabs }).await, NoCode::Invalid);
    w.ok(Act::Tidy { id, tidy: tidy(24, 5) }).await;
    w.ok(Act::Tidy { id, tidy: tidy(720, 4) }).await;
    assert_eq!(w.thing(nova).tidy, Some(tidy(24, 5)));
    w.ok(Act::Tidy { id, tidy: tidy(0, 6) }).await;
    assert_eq!(w.thing(nova).tidy, Some(tidy(0, 6)));
    // The order of what it knows, the same way.
    let sorted = |hand: &[&str], at| Sorted {
        by: SortedBy::Hand,
        hand: hand.iter().map(|it| (*it).into()).collect(),
        at,
        rev: 0,
    };
    assert_eq!(w.no(Act::Panels { id: other, panels: sorted(&["shop"], 5) }).await, NoCode::Invalid);
    assert_eq!(w.no(Act::Panels { id, panels: sorted(&["x".repeat(2_000).as_str()], 5) }).await, NoCode::Invalid);
    for at in [5, 4] {
        w.ok(Act::Panels { id, panels: sorted(if at == 5 { &["shop", ""] } else { &["", "shop"] }, at) }).await;
        assert_eq!(w.thing(nova).panels, Some(sorted(&["shop", ""], 5)), "the later word counts");
    }
    // And the order of the heads over the sessions.
    assert_eq!(w.no(Act::Heads { id: other, heads: sorted(&["Shop"], 5) }).await, NoCode::Invalid);
    assert_eq!(w.no(Act::Heads { id, heads: sorted(&["x".repeat(2_000).as_str()], 5) }).await, NoCode::Invalid);
    for at in [5, 4] {
        w.ok(Act::Heads { id, heads: sorted(if at == 5 { &["Shop", ""] } else { &["", "Shop"] }, at) }).await;
        assert_eq!(w.thing(nova).heads, Some(sorted(&["Shop", ""], 5)), "the later word counts");
    }
    // Of two of the same moment one counts, whichever comes first, or two computers would have two orders.
    for (at, turned) in [(6, false), (7, true)] {
        let mut both = [&["Shop", ""], &["", "Shop"]];
        if turned {
            both.reverse();
        }
        for hand in both {
            w.ok(Act::Heads { id, heads: sorted(hand, at) }).await;
        }
        assert_eq!(w.thing(nova).heads, Some(sorted(&["Shop", ""], at)), "turned {turned}");
    }
    assert_eq!(w.no(Act::Heads { id, heads: sorted(&["Shop"], i64::MAX) }).await, NoCode::Invalid);
    // The same for how helpers are shown: a list or a board.
    let board = |on, at| nova_model::Board { on, at };
    assert_eq!(w.no(Act::Board { id: other, board: board(true, 5) }).await, NoCode::Invalid);
    for (on, at) in [(true, 5), (false, 4)] {
        w.ok(Act::Board { id, board: board(on, at) }).await;
        assert_eq!(w.thing(nova).board, Some(board(true, 5)), "the later choice counts");
    }
    // It talks like any other, once someone is chosen.
    w.look_at(nova).await;
    let (item, text, how) = (ItemId::new(), "say I am here".into(), How::Next);
    w.ok(Act::Say {
        thing: nova,
        item,
        text,
        files: vec![],
        pick: Some(pick("fine")),
        how,
        chosen: vec![],
        by_hand: vec![],
    })
    .await;
    w.ended(nova, 1).await;
    assert_eq!((w.sent(item), w.words(nova)), (Some(Sent::Taken), vec!["I am here"]));
    let made = w.thing(nova).made;
    host.kill_and_start();
    let mut later = Window::open(folder.path());
    later.look_at(nova).await;
    later.until("all of it", |w| w.words(nova) == ["I am here"] && w.things.contains_key(&nova)).await;
    assert_eq!((later.nova, later.thing(nova).made), (Some(nova), made));
}

/// What the person typed as a name is theirs, and a copy of the message is no name.
#[tokio::test]
async fn a_thread_is_called_what_its_agent_calls_it_until_the_person_names_it() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "Hi").await;
    w.ended(thing, 1).await;
    assert_eq!(w.thing(thing).name, "New session", "nobody knows yet what it is about");
    w.say(thing, "say Something about the whales\ncalled Whale stories").await;
    w.ended(thing, 2).await;
    w.until("its name", |w| w.thing(thing).name == "Whale stories").await;
    w.say(thing, "say more\ncalled Other stories").await;
    w.ended(thing, 3).await;
    assert_eq!(w.thing(thing).name, "Whale stories", "it is about the same still");

    let mine = w.thread().await;
    w.look_at(mine).await;
    w.say(mine, "say one\ncalled late Whale stories").await;
    w.ok(Act::Rename { id: mine, name: "Mine".into() }).await;
    w.ended(mine, 1).await;
    w.wait(800).await;
    assert_eq!(w.thing(mine).name, "Mine");

    let copy = w.thread().await;
    w.look_at(copy).await;
    w.say(copy, "say Something about the whales in the sea\ncalled say Something about the whales in the sea").await;
    w.ended(copy, 1).await;
    assert_eq!(w.thing(copy).name, "Say Something about the whales");
}

/// By the rule for all names, whatever its program says.
#[tokio::test]
async fn a_name_that_its_agent_gives_is_as_short_as_all_others() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(
        thing,
        "say Something about the whales\ncalled Session: \"The whales of the northern seas and how they sing.\"",
    )
    .await;
    w.until("its name", |w| w.thing(thing).name == "Whales of the northern seas").await;
}

/// "Fix this" does not say what it is about, so nobody is asked before there is an answer. What the person wrote stays.
#[tokio::test]
async fn first_words_that_say_nothing_get_a_name_after_the_answer() {
    let (_folder, _host, mut w, thing) = desk().await;
    let item = w.say(thing, "fix this").await;
    w.ended(thing, 1).await;
    w.until("its name", |w| w.thing(thing).name == "Till charges twice").await;
    let wrote = |it: &Item| matches!(&it.body, Body::Said(said) if it.id == item && said.text == "fix this");
    assert!(w.all(thing).any(wrote));
    w.say(thing, "say more\ncalled Other stories").await;
    w.ended(thing, 2).await;
    w.wait(300).await;
    assert_eq!(w.thing(thing).name, "Till charges twice", "from now on only the person changes it");
}

/// "Name it anew": by its agent, whatever it was called. The words said in it stay as they are.
#[tokio::test]
async fn a_session_gets_another_name_when_the_person_wants_one() {
    let (_folder, _host, mut w, thing) = desk().await;
    assert_eq!(w.no(Act::NameAnew { id: thing }).await, NoCode::Late, "nothing was said yet");
    assert_eq!(w.no(Act::NameAnew { id: w.nova.unwrap() }).await, NoCode::Invalid);
    w.say(thing, "say Something about the whales\ncalled Whale stories").await;
    w.ended(thing, 1).await;
    w.ok(Act::Rename { id: thing, name: "Mine".into() }).await;
    w.ok(Act::NameAnew { id: thing }).await;
    w.until("its agent's name", |w| w.thing(thing).name == "Whale stories").await;
    assert_eq!(w.ends(thing).len(), 1, "that is no turn");

    // Its agent has none, so it is called after what was said first.
    let other = w.thread().await;
    w.look_at(other).await;
    w.say(other, "say Something about the whales").await;
    w.ended(other, 1).await;
    w.ok(Act::Rename { id: other, name: "Mine".into() }).await;
    w.ok(Act::NameAnew { id: other }).await;
    w.until("its first words", |w| w.thing(other).name == "Say Something about the whales").await;
}

#[tokio::test]
async fn no_agent_is_asked_for_a_name_when_the_person_does_not_want_it() {
    let (_folder, _host, mut w, thing) = desk().await;
    assert_eq!(w.no(Act::Names { id: thing, on: false }).await, NoCode::Invalid);
    w.ok(Act::Names { id: w.nova.unwrap(), on: false }).await;
    w.say(thing, "say Something about the whales\ncalled Whale stories").await;
    w.ended(thing, 1).await;
    w.ok(Act::NameAnew { id: thing }).await;
    w.wait(300).await;
    assert_eq!(w.thing(thing).name, "Say Something about the whales");
    w.ok(Act::Names { id: w.nova.unwrap(), on: true }).await;
    w.ok(Act::NameAnew { id: thing }).await;
    w.until("its agent's name", |w| w.thing(thing).name == "Whale stories").await;
}

/// It costs a request, so nobody asks for it while no window wants it, and what comes late is not for the next answer.
#[tokio::test]
async fn what_could_be_said_next_comes_after_the_end_when_a_window_wants_it() {
    let (_folder, _host, mut w, thing) = desk().await;
    let offers = |w: &Window, thing| {
        let of = |it: &Item| if let Body::Ended(end) = &it.body { Some(end.offers.clone()) } else { None };
        w.all(thing).filter_map(of).collect::<Vec<_>>()
    };
    w.say(thing, "say one\noffers run the test").await;
    w.ended(thing, 1).await;
    w.wait(600).await;
    assert_eq!(offers(&w, thing), [None], "nobody asked for it");

    w.send(Up::Offers(true));
    let thing = w.thread().await;
    w.say(thing, "say one\noffers run the test").await;
    let is = Some("run the test".to_owned());
    w.until("what to say next", |w| offers(w, thing) == [is.clone()]).await;
    // The next message is there before it.
    w.say(thing, "say two\noffers push it").await;
    w.say(thing, "say three").await;
    w.ended(thing, 3).await;
    w.wait(600).await;
    assert_eq!(offers(&w, thing), [is.clone(), None, None], "that was not for this answer");

    // A command is typed and never offered.
    let mut typed = vec![];
    for command in ["/share", " /share all", "@pretend /share"] {
        let thing = w.thread().await;
        w.say(thing, &format!("say one\noffers {command}")).await;
        w.ended(thing, 1).await;
        typed.push((thing, command));
    }
    w.wait(600).await;
    for (thing, command) in typed {
        assert_eq!(offers(&w, thing), [None], "{command}");
    }
    let thing = w.thread().await;
    w.say(thing, "say one\noffers run the test").await;
    w.until("what to say next, as before", |w| offers(w, thing) == [is.clone()]).await;
}

/// No window shows them in Nova's own talk, and each costs a request on the plan of the person.
#[tokio::test]
async fn nobody_asks_nova_itself_for_what_could_be_said_next() {
    let (_folder, _host, mut w, _) = desk().await;
    w.send(Up::Offers(true));
    let nova = w.nova.unwrap();
    w.look_at(nova).await;
    w.ok(Act::Pick { id: nova, pick: desk::pick("fine") }).await;
    w.say(nova, "say one\noffers run the test").await;
    w.ended(nova, 1).await;
    w.wait(600).await;
    let of = |it: &Item| if let Body::Ended(end) = &it.body { Some(end.offers.clone()) } else { None };
    assert_eq!(w.all(nova).filter_map(of).collect::<Vec<_>>(), [None]);
}

#[tokio::test]
async fn a_question_may_be_answered_in_own_words() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "free red: like a rose, green\nsay done").await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    let ask = w.asks(thing)[0].clone();
    let AskKind::Choice { options, free: true, .. } = &ask.kind else { panic!("{ask:?}") };
    assert_eq!((&*options[0].label, &*options[0].note, &*options[1].note), ("red", "like a rose", ""));
    w.ok(Act::Answer { ask: ask.id, answer: Answer::Words("blue".into()) }).await;
    w.ended(thing, 1).await;
    assert_eq!(w.words(thing), ["Heard Words(\"blue\")", "done"]);
}

#[tokio::test]
async fn a_page_remembers_where_it_went_and_keeps_the_name_a_person_gave() {
    let (folder, mut host, mut w, thread) = desk().await;
    let kind = Kind::Page { url: "https://a.test/".into(), profile: Profile::Mine };
    let id = w.make(kind).await;
    let went = |url: &str, title: &str| Act::Went { id, url: url.into(), title: title.into() };
    let is = |w: &Window| {
        let page = w.thing(id);
        let Kind::Page { url, .. } = &page.kind else { panic!("{page:?}") };
        (url.clone(), page.name.clone())
    };
    w.ok(went("https://a.test/one", " One \n page ")).await;
    assert_eq!(is(&w), ("https://a.test/one".into(), "One page".into()));
    w.ok(went("https://a.test/two", "")).await;
    assert_eq!(is(&w), ("https://a.test/two".into(), "https://a.test/two".into()));
    w.ok(Act::Rename { id, name: "Mine".into() }).await;
    w.ok(went("https://a.test/three", "Three")).await;
    assert_eq!(is(&w), ("https://a.test/three".into(), "Mine".into()));
    assert_eq!(w.no(went(&"x".repeat(9_000), "")).await, NoCode::Invalid);
    assert_eq!(
        w.no(Act::Went { id: thread, url: "https://b.test/".into(), title: String::new() }).await,
        NoCode::Invalid
    );
    host.kill_and_start();
    let mut later = Window::open(folder.path());
    later.until("the page", |w| w.things.contains_key(&id)).await;
    assert_eq!(is(&later), ("https://a.test/three".into(), "Mine".into()));
}

#[tokio::test]
async fn what_agents_may_do_counts_from_the_next_message_on_and_after_a_restart() {
    let (folder, mut host, mut w, thing) = desk().await;
    let at = folder.path();
    let starts = || told(at).iter().filter(|line| line.starts_with("start ")).count();
    w.say(thing, "say One").await;
    w.ended(thing, 1).await;
    assert!(!told(at).iter().any(|line| line.starts_with("rights ")), "it asks nobody, as always");
    w.ok(Act::Rights(Rights::Reads)).await;
    w.say(thing, "say Two").await;
    w.ended(thing, 2).await;
    assert!(told(at).contains(&"rights Reads".into()), "{:?}", told(at));
    let again = told(at).into_iter().rfind(|line| line.starts_with("start ")).unwrap();
    assert!(again.contains("talk-1"), "it goes on with the same talk: {again}");
    let before = starts();
    w.say(thing, "say Three").await;
    w.ended(thing, 3).await;
    assert_eq!(starts(), before, "nothing changed, so the program stays");
    assert_eq!(w.rights, Some(Rights::Reads));

    host.kill_and_start();
    let mut w = Window::open(at);
    w.look_at(thing).await;
    w.say(thing, "say Four").await;
    w.ended(thing, 4).await;
    assert_eq!(told(at).iter().filter(|line| **line == "rights Reads").count(), 2);
    assert_eq!(w.rights, Some(Rights::Reads), "a window that comes hears it");
}

/// What the agent of a session may do now, as Nova's own tool that shows a command says it.
async fn may(w: &mut Window, thing: ThingId) -> Rights {
    let turns = w.ends(thing).len();
    w.say(thing, r#"tool open {"what": "$ echo hello"}"#).await;
    w.ended(thing, turns + 1).await;
    let said = w.words(thing).last().unwrap().to_string();
    let all = [("Opened", Rights::All), ("your own shell", Rights::Asks), ("only read", Rights::Reads)];
    all.into_iter().find(|it| said.contains(it.0)).unwrap_or_else(|| panic!("{said}")).1
}

#[tokio::test]
async fn one_session_may_less_or_more_than_the_others_on_its_computer() {
    let (folder, mut host, mut w, thing) = desk().await;
    let at = folder.path();
    let other = w.thread().await;
    let here = |rights| Act::RightsHere { thing, rights };
    let told = || told(at).iter().filter(|line| **line == "rights Reads").count();
    w.ok(here(Some(Rights::Reads))).await;
    assert_eq!((may(&mut w, thing).await, told()), (Rights::Reads, 1), "its program is told too");
    assert_eq!((may(&mut w, other).await, told()), (Rights::All, 1));
    assert_eq!(w.rights, Some(Rights::All), "and nothing changed for the computer");

    host.kill_and_start();
    let mut w = Window::open(at);
    w.look_at(thing).await;
    w.look_at(other).await;
    let row = w.things[&thing].rights;
    assert_eq!(row, Some(JustHere { rights: Rights::Reads, over: Rights::All }), "every window can say it");
    assert_eq!(may(&mut w, thing).await, Rights::Reads);

    // More than the others.
    w.ok(Act::Rights(Rights::Asks)).await;
    w.ok(here(Some(Rights::All))).await;
    assert_eq!((may(&mut w, thing).await, may(&mut w, other).await), (Rights::All, Rights::Asks));
    // Who makes the computer stricter means all of them. Taken back, all is as it was.
    w.ok(Act::Rights(Rights::Reads)).await;
    assert_eq!((may(&mut w, thing).await, may(&mut w, other).await), (Rights::Reads, Rights::Reads));
    w.ok(Act::Rights(Rights::Asks)).await;
    assert_eq!((may(&mut w, thing).await, may(&mut w, other).await), (Rights::All, Rights::Asks));
    w.ok(here(None)).await;
    assert_eq!(may(&mut w, thing).await, Rights::Asks);

    let page = ThingId::new();
    let kind = Kind::Page { url: "https://a.test/".into(), profile: Profile::Mine };
    let workspace = w.things[&thing].workspace;
    w.ok(Act::Make { id: page, workspace, kind, name: None }).await;
    assert_eq!(w.no(Act::RightsHere { thing: page, rights: Some(Rights::All) }).await, NoCode::Invalid);
}

/// Each of the six by itself: one that may more or less than the others is told so with its next words, and no other one is.
#[tokio::test]
async fn one_agent_may_differ_from_the_others_and_its_program_is_told_so() {
    // With whether its maker has a check of its own.
    let six =
        [("claude", true), ("codex", true), ("antigravity", true), ("grok", true), ("omp", false), ("devin", true)];
    let folder = tempfile::tempdir().unwrap();
    let can = |auto: bool| serde_json::json!({"holds_asks": true, "holds_auto": auto});
    let all = six.map(|(name, auto)| {
        serde_json::json!({"name": name, "label": name, "version": "1", "signed_in": true, "can": can(auto)})
    });
    std::fs::write(folder.path().join("agents.json"), serde_json::json!(all).to_string()).unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.until("who it is", |w| w.nova.is_some()).await;
    let nova = w.nova.unwrap();
    let rights = || told(folder.path()).into_iter().filter(|line| line.starts_with("rights ")).collect::<Vec<_>>();
    w.ok(Act::Rights(Rights::Asks)).await;
    let mut sessions = vec![];
    for (name, _) in six {
        sessions.push(w.thread_with(Pick { agent: name.into(), model: None, effort: None }).await);
    }
    let may = |agent: &str, rights| Act::AgentMay { id: nova, agent: agent.into(), rights };
    for (n, (name, auto)) in six.into_iter().enumerate() {
        let (one, other) = (sessions[n], (n + 1) % six.len());
        let mut turns = 0;
        for (chosen, says) in [
            (Some(Rights::Auto), Some(if auto { "rights Auto" } else { "rights Asks" })),
            // It asks nobody, and so nothing is written of it.
            (Some(Rights::All), None),
            (None, Some("rights Asks")),
        ] {
            w.ok(may(name, chosen)).await;
            let before = rights().len();
            w.say_to(one, "say One", name).await;
            turns += 1;
            w.ended(one, turns).await;
            assert_eq!(rights()[before..].first().map(String::as_str), says, "{name} {chosen:?}");
            if chosen == Some(Rights::All) {
                let new = w.thread_with(Pick { agent: six[other].0.into(), model: None, effort: None }).await;
                w.say_to(new, "say Two", six[other].0).await;
                w.ended(new, 1).await;
                assert_eq!(rights()[before..], ["rights Asks"], "{} is as it was", six[other].0);
            }
        }
    }

    // Who makes the computer stricter means this one too. After a restart it is the same.
    w.ok(may("codex", Some(Rights::All))).await;
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.look_at(sessions[1]).await;
    w.until("the row of the computer", |w| w.things.contains_key(&nova)).await;
    let row = w.things[&nova].differs.clone();
    let its = JustHere { rights: Rights::All, over: Rights::Asks };
    assert_eq!(row, [nova_model::AgentMay { agent: "codex".into(), may: its }], "every window can say it");
    for (computer, says) in [(Rights::Reads, vec!["rights Reads"]), (Rights::Asks, vec![])] {
        w.ok(Act::Rights(computer)).await;
        let before = rights().len();
        let turns = w.ends(sessions[1]).len();
        w.say_to(sessions[1], "say Three", "codex").await;
        w.ended(sessions[1], turns + 1).await;
        assert_eq!(rights()[before..], says);
    }

    // What a session chose for itself is said over what counts for its agent.
    w.ok(Act::RightsHere { thing: sessions[1], rights: Some(Rights::Asks) }).await;
    let turns = w.ends(sessions[1]).len();
    w.say_to(sessions[1], "say Four", "codex").await;
    w.ended(sessions[1], turns + 1).await;
    assert_eq!(rights().last().map(String::as_str), Some("rights Asks"));
    let row = w.things[&sessions[1]].rights;
    assert_eq!(row, Some(JustHere { rights: Rights::Asks, over: Rights::All }));

    assert_eq!(w.no(may("nobody", Some(Rights::All))).await, NoCode::Missing);
    let other = Act::AgentMay { id: sessions[0], agent: "codex".into(), rights: None };
    assert_eq!(w.no(other).await, NoCode::Invalid);
    // A device that was away does not widen what was narrowed since.
    let hour = u128::from(60 * 60_000_u64) << 80;
    let ago = ActId(uuid::Uuid::from_u128(ActId::new().0.as_u128() - hour));
    let late = w.act_as(ago, may("codex", Some(Rights::Auto))).await;
    assert!(matches!(late, Outcome::No(no) if no.code == NoCode::Late));
}

/// Neither by a helper nor through a session beside it an agent comes to more than the person lets it.
#[tokio::test]
async fn what_a_session_starts_or_tells_may_no_more_than_itself() {
    let (_folder, _host, mut w, thing) = desk().await;
    // In the same project, for a session reaches no other one.
    let (other, me) = (ThingId::new(), w.things[&thing].clone());
    w.ok(Act::Make { id: other, workspace: me.workspace, kind: me.kind, name: Some("Taxes".into()) }).await;
    w.look_at(other).await;
    w.ok(Act::RightsHere { thing, rights: Some(Rights::Reads) }).await;
    for (n, alone) in [false, true].into_iter().enumerate() {
        let start = serde_json::json!({"name": format!("Helper {n}"), "words": "say Here", "alone": alone});
        w.say(thing, &format!("tool start {start}")).await;
        let name = format!("Helper {n}");
        w.until("it is there", |w| w.things.values().any(|it| it.name == name)).await;
        let new = w.things.values().find(|it| it.name == name).unwrap().id;
        w.look_at(new).await;
        w.ended(new, 1).await;
        w.until("both rest", |w| !w.busy(thing) && !w.busy(new)).await;
        assert_eq!(may(&mut w, new).await, Rights::Reads, "alone: {alone}");
        // Its own choice does not free it from the one that it works for. One that stands alone it does.
        w.ok(Act::RightsHere { thing: new, rights: Some(Rights::All) }).await;
        assert_eq!(may(&mut w, new).await, if alone { Rights::All } else { Rights::Reads });
        w.until("both rest", |w| !w.busy(thing) && !w.busy(new)).await;
    }
    let tell = r#"tool say {"to": "Taxes", "words": "say Done for you"}"#;
    let turns = w.ends(thing).len();
    w.say(thing, tell).await;
    w.ended(thing, turns + 1).await;
    assert!(w.words(thing).last().unwrap().contains("do more than you"), "{:?}", w.words(thing));
    assert!(w.words(other).is_empty());
    w.ok(Act::RightsHere { thing, rights: None }).await;
    w.say(thing, tell).await;
    w.until("it hears it", |w| w.words(other).contains(&"Done for you")).await;
}

#[tokio::test]
async fn an_older_choice_for_one_session_does_not_undo_a_newer_one() {
    let (_folder, _host, mut w, thing) = desk().await;
    let ago = |ms: u64| ActId(uuid::Uuid::from_u128(ActId::new().0.as_u128() - (u128::from(ms) << 80)));
    let hour = 60 * 60_000;
    let all = || Act::RightsHere { thing, rights: Some(Rights::All) };
    w.ok(Act::RightsHere { thing, rights: Some(Rights::Reads) }).await;
    assert!(matches!(w.act_as(ago(hour), all()).await, Outcome::No(no) if no.code == NoCode::Late));
    // Nor one that was made for all of them since.
    let other = w.thread().await;
    w.ok(Act::Rights(Rights::Reads)).await;
    let late = Act::RightsHere { thing: other, rights: Some(Rights::All) };
    assert!(matches!(w.act_as(ago(hour), late).await, Outcome::No(no) if no.code == NoCode::Late));
    w.ok(all()).await;
}

/// Auto counts from the next message on, in the same talk and also after a restart. What runs keeps what it began with.
#[tokio::test]
async fn auto_counts_from_the_next_message_on() {
    let (folder, mut host, mut w, thing) = desk().await;
    let at = folder.path();
    let log = |start: &str| told(at).into_iter().filter(|line| line.starts_with(start)).collect::<Vec<_>>();
    w.say(thing, "hold\nsay One").await;
    w.until("it works", |w| matches!(w.thing(thing).mark, Mark::Working { .. })).await;
    w.until("it has begun", |_| !log("start ").is_empty()).await;
    w.ok(Act::Rights(Rights::Auto)).await;
    std::fs::write(at.join("go"), "").unwrap();
    w.ended(thing, 1).await;
    assert!(w.words(thing).contains(&"One") && log("rights ").is_empty(), "{:?}", told(at));
    w.say(thing, "note It has no Auto here.\nsay Two").await;
    w.ended(thing, 2).await;
    assert_eq!(log("rights "), ["rights Auto"]);
    assert!(log("start ").last().unwrap().contains("talk-1"), "{:?}", log("start "));
    assert!(w.all(thing).any(|it| matches!(&it.body, Body::Note(words) if words == "It has no Auto here.")));
    host.kill_and_start();
    let mut w = Window::open(at);
    w.look_at(thing).await;
    w.say(thing, "note It has no Auto here.\nsay Three").await;
    w.ended(thing, 3).await;
    let notes = |w: &Window| w.all(thing).filter(|it| matches!(it.body, Body::Note(_))).count();
    assert_eq!(notes(&w), 1, "the last one says the same");
    for (n, words) in [(4, "It has Auto again."), (5, "It has no Auto here.")] {
        w.say(thing, &format!("note {words}")).await;
        w.ended(thing, n).await;
    }
    assert_eq!(notes(&w), 3, "something else was said in between");
    assert_eq!(log("rights "), ["rights Auto", "rights Auto"]);
    assert_eq!(w.rights, Some(Rights::Auto));
}

/// The person chose Auto, and its program has no check of its own.
#[tokio::test]
async fn who_has_no_check_of_its_own_asks_first_under_auto() {
    let folder = tempfile::tempdir().unwrap();
    let can = serde_json::json!({"holds_asks": true, "holds_auto": false});
    let other = serde_json::json!([{"name": "other", "label": "Other", "version": "1", "signed_in": true, "can": can}]);
    std::fs::write(folder.path().join("agents.json"), other.to_string()).unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(Pick { agent: "other".into(), model: None, effort: None }).await;
    w.ok(Act::Rights(Rights::Auto)).await;
    w.say_to(thing, "say One", "other").await;
    w.ended(thing, 1).await;
    assert!(told(folder.path()).contains(&"rights Asks".into()), "{:?}", told(folder.path()));
    // Its talk says so once, also when its program begins anew.
    w.ok(Act::Rights(Rights::All)).await;
    w.say_to(thing, "say Two", "other").await;
    w.ended(thing, 2).await;
    w.ok(Act::Rights(Rights::Auto)).await;
    w.say_to(thing, "say Three", "other").await;
    w.ended(thing, 3).await;
    let notes = w.all(thing).filter_map(|it| if let Body::Note(it) = &it.body { Some(&**it) } else { None });
    assert_eq!(notes.collect::<Vec<_>>(), ["Other doesn't support Auto, so it asks first."]);
}

/// One that can neither check nor ask does not run at all, and nothing says that it asks first. With several that only
/// ask, the talk says it once of each.
#[tokio::test]
async fn it_is_said_once_of_each_agent_that_asks_first_and_of_none_that_cannot() {
    let folder = tempfile::tempdir().unwrap();
    let agent = |name: &str, asks: bool| {
        let can = serde_json::json!({"holds_asks": asks, "holds_auto": false});
        serde_json::json!({"name": name, "label": name, "version": "1", "signed_in": true, "can": can})
    };
    let all = serde_json::json!([agent("one", true), agent("two", true), agent("none", false)]);
    std::fs::write(folder.path().join("agents.json"), all.to_string()).unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(Pick { agent: "one".into(), model: None, effort: None }).await;
    w.ok(Act::Rights(Rights::Auto)).await;
    for (n, name) in ["none", "one", "two", "one", "two"].into_iter().enumerate() {
        w.say_to(thing, "say Hello", name).await;
        w.ended(thing, n + 1).await;
    }
    assert!(matches!(&w.ends(thing)[0], Why::Failed(it) if it.contains("can't be set to ask")), "{:?}", w.ends(thing));
    let notes: Vec<_> = w.notes(thing).into_iter().filter(|it| !it.contains("got a summary")).collect();
    assert_eq!(notes, ["one doesn't support Auto, so it asks first.", "two doesn't support Auto, so it asks first."]);
}

/// A device that was away for a week does not widen what was narrowed at the computer meanwhile.
#[tokio::test]
async fn an_older_choice_of_rights_does_not_undo_a_newer_one() {
    const MINUTE: u64 = 60_000;
    // As a device makes it whose clock says so.
    let ago = |ms: u64| ActId(uuid::Uuid::from_u128(ActId::new().0.as_u128() - (u128::from(ms) << 80)));
    let week = 7 * 24 * 60 * MINUTE;
    let (folder, mut host, mut w, _) = desk().await;
    // All that waited on one device comes in its order, however old.
    assert_eq!(w.act_as(ago(week + MINUTE), Act::Rights(Rights::All)).await, Outcome::Ok);
    assert_eq!(w.act_as(ago(week - 60 * MINUTE), Act::Rights(Rights::Asks)).await, Outcome::Ok);
    w.ok(Act::Rights(Rights::Reads)).await;
    let late = ago(week);
    let Outcome::No(no) = w.act_as(late, Act::Rights(Rights::All)).await else { panic!("it was widened again") };
    assert_eq!((no.code, no.words.lines().count()), (NoCode::Late, 1), "{}", no.words);
    assert_eq!(w.rights, Some(Rights::Reads));

    // It is asked again after the engine was gone, and so is one that waited elsewhere.
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.until("what counts", |w| w.rights.is_some()).await;
    assert_eq!(w.rights, Some(Rights::Reads));
    for id in [late, ago(60 * MINUTE)] {
        assert!(matches!(w.act_as(id, Act::Rights(Rights::All)).await, Outcome::No(_)));
    }

    // A clock that is some minutes behind, and one that is a day ahead and stops nobody after it.
    assert_eq!(w.act_as(ago(3 * MINUTE), Act::Rights(Rights::Asks)).await, Outcome::Ok);
    let ahead = ActId(uuid::Uuid::from_u128(ActId::new().0.as_u128() + (u128::from(24 * 60 * MINUTE) << 80)));
    assert_eq!(w.act_as(ahead, Act::Rights(Rights::All)).await, Outcome::Ok);
    w.ok(Act::Rights(Rights::Reads)).await;
    w.until("the last one", |w| w.rights == Some(Rights::Reads)).await;
}

/// A sentence for a person has the name that they know, and not the one that Nova has for it inside.
#[tokio::test]
async fn what_goes_wrong_is_said_with_the_name_that_a_person_knows() {
    use nova_agents::{Agent, Event, Later, Session, Start};
    use nova_host::{Options, Within};
    use std::sync::Arc;

    /// The real one's names. It takes no order about what it may do, and its program ends at once.
    struct Ends(Arc<dyn Agent>);

    impl Agent for Ends {
        fn name(&self) -> &str {
            self.0.name()
        }

        fn label(&self) -> String {
            self.0.label()
        }

        fn look(&self) -> Later<'_, AgentInfo> {
            Box::pin(async { AgentInfo { name: self.name().into(), label: self.label(), ..AgentInfo::default() } })
        }

        fn start(&self, _: Start) -> Later<'_, Session> {
            Box::pin(async {
                let (tell, _) = tokio::sync::mpsc::channel(1);
                let (into, events) = tokio::sync::mpsc::channel(1);
                into.send(Event::Gone(Why::CutOff)).await.unwrap();
                Session { tell, events, straight: Default::default() }
            })
        }
    }

    let real = nova_agents::agents(vec![]);
    let names: Vec<_> = real.iter().map(|it| (it.name().to_owned(), it.label())).collect();
    assert!(names.len() >= 6 && names.iter().all(|(name, label)| name != label), "{names:?}");
    let folder = tempfile::tempdir().unwrap();
    let options = Options {
        folder: folder.path().into(),
        name: "Here".into(),
        agents: real.into_iter().map(|it| Arc::new(Ends(it)) as Arc<dyn Agent>).collect(),
        limits: Default::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut w = Window::open(folder.path());
    for (name, label) in names {
        let thing = w.thread_with(Pick { agent: name.clone(), model: None, effort: None }).await;
        w.ok(Act::Rights(Rights::All)).await;
        w.say_to(thing, "say Hello", &name).await;
        w.ended(thing, 1).await;
        w.ok(Act::Rights(Rights::Asks)).await;
        w.say_to(thing, "say Hello again", &name).await;
        w.ended(thing, 2).await;
        let instead = "Choose another agent, or set Agent permissions to Bypass in Settings.";
        let expect = [
            Why::Failed(format!("{label} closed before it was ready.")),
            Why::Failed(format!("{label} can't be set to ask before commands. {instead}")),
        ];
        assert_eq!(w.ends(thing), expect, "{name}");
    }
}

#[tokio::test]
async fn an_agent_that_cannot_be_told_does_not_work_with_more_than_is_allowed() {
    let (folder, _host, mut w, thing) = desk().await;
    std::fs::write(folder.path().join("free"), "").unwrap();
    w.ok(Act::Rights(Rights::Asks)).await;
    w.say(thing, "say Hello").await;
    w.ended(thing, 1).await;
    let why = format!("{:?}", w.ends(thing));
    assert!(why.contains("Pretend can't be set to ask before commands"), "{why}");
    assert!(!told(folder.path()).iter().any(|line| line.starts_with("start ")));
    w.ok(Act::Rights(Rights::All)).await;
    w.say(thing, "say Hello again").await;
    w.until("it works", |w| w.words(thing).contains(&"Hello again")).await;
}

/// Nova's own tool shows a command in a terminal. There the vendor's program would ask nobody.
#[tokio::test]
async fn a_command_does_not_go_around_what_agents_may_do() {
    let (_folder, _host, mut w, thing) = desk().await;
    let command = r#"tool open {"what": "$ echo hello"}"#;
    for (n, (rights, says)) in [
        (Rights::Asks, "Run it with your own shell"),
        // What is risky its own program says, and that sees only its own shell.
        (Rights::Auto, "Run it with your own shell"),
        (Rights::Reads, "only read"),
        (Rights::All, "Opened"),
    ]
    .into_iter()
    .enumerate()
    {
        w.ok(Act::Rights(rights)).await;
        w.say(thing, command).await;
        w.ended(thing, n + 1).await;
        assert!(w.words(thing).last().unwrap().contains(says), "{rights:?}: {:?}", w.words(thing));
        let terminals = w.things.values().filter(|it| matches!(it.kind, Kind::Terminal { .. })).count();
        assert_eq!(terminals, usize::from(rights == Rights::All));
    }
}

/// Over a slow line goes what somebody looks at: not a word of what a command prints, until its last lines are asked for.
#[tokio::test]
async fn a_quiet_window_gets_the_last_lines_of_a_command_only_when_it_asks() {
    let (folder, _host, mut w, thing) = desk().await;
    let mut phone = Window::open(folder.path());
    phone.send(Up::Prints(false));
    phone.send(Up::Open { thing, since: None, last: 30 });
    let lines = |to: usize| (1..=to).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\\n");
    let goes: Vec<_> = (3..60).map(|n| format!("prints npm test => {}\nsleep 40", lines(n))).collect();
    w.say(
        thing,
        &format!(
            "run npm test => {}\nsleep 500\n{}\nprints npm test => {}\nhold\nran npm test => 60 passed",
            lines(2),
            goes.join("\n"),
            lines(60)
        ),
    )
    .await;
    let call = |w: &Window| {
        w.all(thing)
            .find_map(|it| if let Body::Call(call) = &it.body { Some((it.id, it.rev, call.clone())) } else { None })
    };
    phone.until("the command", |w| call(w).is_some()).await;
    let (item, rev, first) = call(&phone).unwrap();
    assert_eq!((&*first.target, &*first.out), ("npm test", ""), "it did not ask");
    let ask = |w: &Window, had| w.send(Up::Get { id: 0, get: Get::Prints { thing, item, had } });
    let (mut had, mut text) = (0, String::new());
    let began = std::time::Instant::now();
    while !text.ends_with("line 60") {
        let at = phone.got.len();
        ask(&phone, had);
        phone.until("what it prints", |w| w.got.len() > at).await;
        let Got::Prints { text: now, had: mark, over: false } = phone.got[at].clone() else {
            panic!("{:?}", phone.got[at])
        };
        assert!(now != text && now.lines().count() <= 12, "{now}");
        (text, had) = (now, mark);
    }
    let most = began.elapsed().as_millis() as usize / 400 + 2;
    assert!(phone.got.len() <= most, "{} answers, at most {most}", phone.got.len());
    assert_eq!(text.lines().next(), Some("line 49"));
    let (_, now, out) = call(&phone).unwrap();
    assert_eq!((now, &*out.out), (rev, ""), "nothing of it came by itself");
    w.until("a window on a computer has all of it", |w| call(w).is_some_and(|it| it.2.out.ends_with("line 60"))).await;
    // One that waits hears that it is over, and what came out of it comes by itself.
    let at = phone.got.len();
    ask(&phone, had);
    std::fs::write(folder.path().join("go"), "").unwrap();
    phone.until("the end", |w| w.got.len() > at).await;
    assert!(matches!(phone.got[at], Got::Prints { over: true, .. }), "{:?}", phone.got[at]);
    phone.until("what came of it", |w| call(w).is_some_and(|it| it.2.out == "60 passed")).await;
}

/// Stopping or deleting a session while a turn is still preparing must never hand the message to the agent.
#[tokio::test]
async fn stopping_or_deleting_before_a_message_goes_out_never_reaches_the_agent() {
    use desk::puppet::{Here, Puppet, pick_of};
    use nova_agents::Tell;
    use std::process::Command;

    let room = tempfile::tempdir().unwrap();
    let work = room.path().join("shop");
    std::fs::create_dir(&work).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "Kim"],
        &["config", "user.email", "kim@example.com"],
    ] {
        assert!(Command::new("git").args(args).current_dir(&work).status().unwrap().success());
    }
    std::fs::write(work.join("a.txt"), "hello\n").unwrap();
    assert!(Command::new("git").args(["add", "-A"]).current_dir(&work).status().unwrap().success());
    assert!(Command::new("git").args(["commit", "-qm", "First"]).current_dir(&work).status().unwrap().success());

    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(&room.path().join("nova"), &[&agent]);
    let mut w = Window::open(&room.path().join("nova"));
    let space = WorkspaceId::new();
    w.ok(Act::MakeWorkspace { id: space, name: "Shop".into(), folder: Some(work.to_string_lossy().into_owned()) })
        .await;

    let make = async |w: &mut Window, programs: &mut desk::puppet::Programs| {
        let thing = ThingId::new();
        w.ok(Act::Make {
            id: thing,
            workspace: space,
            kind: Kind::Thread { pick: Some(pick_of("a")) },
            name: Some("Work".into()),
        })
        .await;
        w.look_at(thing).await;
        w.say(thing, "warm up").await;
        let mut p = programs.next().await;
        p.answer("ready").await;
        w.ended(thing, 1).await;
        (thing, p)
    };

    // It is kept right before it hands the message over. Else that could be done before a stop has even arrived, and no promise
    // is broken by it.
    let at = |what: &str| room.path().join("nova").join(format!("{what}-hands"));
    let holds = |thing: ThingId| std::fs::write(at("holds"), thing.to_string()).unwrap();
    let held = async || {
        while !at("held").exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let goes_on = || {
        std::fs::remove_file(at("holds")).unwrap();
        // It can write that once more while the other goes.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::remove_file(at("held")).unwrap();
    };

    let (thing, mut p) = make(&mut w, &mut programs).await;
    for round in 0..25 {
        holds(thing);
        let item = w.say(thing, &format!("round {round}")).await;
        w.until("claimed", |w| w.sent(item) == Some(Sent::Starting)).await;
        held().await;
        w.ok(Act::Stop { thing }).await;
        goes_on();
        tokio::select! {
            told = p.told.recv() => match told {
                Some(Tell::Name(_)) => {}
                other => panic!("round {round}: stopped message reached the agent: {other:?}"),
            },
            () = w.ended(thing, round + 2) => {}
        }
        assert_eq!(w.sent(item), Some(Sent::NotSent), "round {round}: stopped before sending must be NotSent");
    }

    for round in 0..10 {
        let (thing, mut p) = make(&mut w, &mut programs).await;
        holds(thing);
        let item = w.say(thing, &format!("delete {round}")).await;
        w.until("claimed", |w| w.sent(item) == Some(Sent::Starting)).await;
        held().await;
        w.ok(Act::Delete { id: thing }).await;
        goes_on();
        while let Some(told) = p.told.recv().await {
            if !matches!(told, Tell::Name(_)) {
                panic!("delete {round}: deleted message reached the agent: {told:?}");
            }
        }
    }
}

/// Nova has looked, and the message is just about to go. A delete that comes now is confirmed after that, and never before.
#[tokio::test]
async fn what_is_confirmed_as_deleted_hears_nothing_from_then_on() {
    use desk::puppet::{Here, Puppet, pick_of};
    use nova_agents::Tell;

    let room = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(room.path(), &[&agent]);
    let mut w = Window::open(room.path());
    let space = w.workspace().await;
    let thing = ThingId::new();
    let kind = Kind::Thread { pick: Some(pick_of("a")) };
    w.ok(Act::Make { id: thing, workspace: space, kind, name: Some("Work".into()) }).await;
    w.look_at(thing).await;
    std::fs::write(room.path().join("holds-goes"), thing.to_string()).unwrap();
    w.say(thing, "one").await;
    let mut p = programs.next().await;
    while !room.path().join("held-goes").exists() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let id = ActId::new();
    w.send(Up::Do(Do { id, act: Act::Delete { id: thing } }));
    w.wait(300).await;
    let is_done = |w: &Window| w.done.iter().any(|it| it.0 == id);
    assert!(!is_done(&w), "confirmed, and the message goes after that");
    std::fs::remove_file(room.path().join("holds-goes")).unwrap();
    assert!(matches!(p.hear().await, Tell::Say { .. }));
    w.until("deleted", is_done).await;
}

/// Answering an agent's question after the turn has ended (during post-turn cleanup) or after Stop must be refused as too late.
#[tokio::test]
async fn answering_an_agent_question_after_turn_ends_or_stops_is_refused_as_late() {
    use desk::puppet::{Here, Puppet, pick_of};
    use nova_agents::Event;

    let room = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(&room.path().join("nova"), &[&agent]);
    let mut w = Window::open(&room.path().join("nova"));
    let space = w.workspace().await;
    let thing = ThingId::new();
    w.ok(Act::Make {
        id: thing,
        workspace: space,
        kind: Kind::Thread { pick: Some(pick_of("a")) },
        name: Some("Work".into()),
    })
    .await;
    w.look_at(thing).await;

    w.ok(Act::Rights(Rights::Asks)).await;
    // Case 1: Agent asks a question, then ends with CutOff (entering the 1s post-loop async gap before end_turn).
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.tell(Event::Ask {
        helper: None,
        site: None,
        key: "q1".into(),
        kind: AskKind::Permission { tool: Tool::Run, target: "rm -rf".into(), always: false },
        text: "Run rm -rf?".into(),
        why: String::new(),
        wants: Wants::Leave,
    })
    .await;
    w.until("question open", |w| w.asks(thing).len() == 1).await;
    let ask1 = w.asks(thing)[0].id;
    // Keep p.events alive so Worker::turn stays in its post-loop CutOff wait before end_turn runs.
    p.end(key, Why::CutOff).await;
    w.wait(150).await;

    assert_eq!(
        w.no(Act::Answer { ask: ask1, answer: Answer::Allow }).await,
        NoCode::Late,
        "answer during post-loop cleanup must be refused as late"
    );
    w.ended(thing, 1).await;
    let item1 = w.all(thing).find(|it| it.id == ItemId(ask1.0)).unwrap();
    assert!(matches!(&item1.body, Body::Ask(a) if a.state == AskState::Over), "{item1:?}");
    drop(p);

    // Case 2: Agent asks a question, person clicks Stop, then an answer arrives before the agent exits.
    w.say(thing, "second").await;
    let mut p2 = programs.next().await;
    let key2 = p2.begin().await;
    p2.tell(Event::Ask {
        helper: None,
        site: None,
        key: "q2".into(),
        kind: AskKind::Permission { tool: Tool::Run, target: "deploy".into(), always: false },
        text: "Deploy?".into(),
        why: String::new(),
        wants: Wants::Leave,
    })
    .await;
    w.until("second question open", |w| w.asks(thing).len() == 2).await;
    let ask2 = w.asks(thing)[1].id;
    w.ok(Act::Stop { thing }).await;
    assert_eq!(
        w.no(Act::Answer { ask: ask2, answer: Answer::Allow }).await,
        NoCode::Late,
        "answer after Stop must be refused as late"
    );
    p2.end(key2, Why::Stopped).await;
    w.ended(thing, 2).await;
    let item2 = w.all(thing).find(|it| it.id == ItemId(ask2.0)).unwrap();
    assert!(matches!(&item2.body, Body::Ask(a) if a.state == AskState::Over), "{item2:?}");
}

/// "Done in 9 h" stood under two seconds of work, for the person had slept over its question.
#[tokio::test]
async fn what_a_turn_took_leaves_out_what_it_waited_for_the_person() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let thing = w.thread().await;
    w.say(thing, "ask npm test\nsay Good").await;
    w.until("a question", |w| w.asks(thing).len() == 1).await;
    w.wait(2_500).await;
    let ask = w.asks(thing)[0].id;
    w.ok(Act::Answer { ask, answer: Answer::Allow }).await;
    w.ended(thing, 1).await;
    let all: Vec<_> = w.all(thing).collect();
    let (first, last) = (all.first().unwrap().at, all.last().unwrap());
    let Body::Ended(ended) = &last.body else { panic!("{last:?}") };
    assert!(ended.took > 0 && last.at - first - ended.took >= 2_400, "{} of {}", ended.took, last.at - first);
}
