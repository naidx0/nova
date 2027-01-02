//! A request that its model refused: what Nova does about it by itself, each thing once, and what it asks then.
#![allow(clippy::unwrap_used)]

use crate::{desk, house};

use desk::{Engine, Window, told};
use nova_model::*;
use std::{fs, path::Path};

const GO_ON: &str = "Go on where you stopped.";
const FRESH: &str = "Pretend started fresh with a summary.";
const TOO_LONG_FOR_THAT: &str = "Conversation too long. Press esc twice to go up a few messages and try again.";

async fn desk(begins: fn(&Path) -> Engine) -> (tempfile::TempDir, Engine, Window, ThingId) {
    let folder = tempfile::tempdir().unwrap();
    let host = begins(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.look_at(thing).await;
    w.say(thing, "full 62\nsay One").await;
    w.ended(thing, 1).await;
    (folder, host, w, thing)
}

/// The same with a second agent there.
async fn two() -> (tempfile::TempDir, Engine, Window, ThingId) {
    desk(|folder| {
        let all = r#"[{"name": "made", "label": "Made up", "version": "1", "signed_in": true}]"#;
        fs::write(folder.join("agents.json"), all).unwrap();
        Engine::start(folder)
    })
    .await
}

fn made() -> Pick {
    Pick { agent: "made".into(), ..desk::pick("fine") }
}

fn labels(it: &Decision) -> Vec<&str> {
    it.choices.iter().map(|it| it.label.as_str()).collect()
}

fn open(w: &Window) -> Vec<&Decision> {
    w.decisions.iter().filter(|it| it.state == Decided::Open).collect()
}

async fn asks(w: &mut Window, title: &str) -> Decision {
    w.until(title, |w| open(w).iter().any(|it| it.title == title)).await;
    open(w).into_iter().find(|it| it.title == title).unwrap().clone()
}

/// How often a line that begins so stands in what the agent was told.
fn times(folder: &Path, begins: &str) -> usize {
    told(folder).iter().filter(|line| line.starts_with(begins)).count()
}

fn did(w: &Window, thing: ThingId, target: &str) -> usize {
    w.all(thing).filter(|it| matches!(&it.body, Body::Call(it) if it.target == target)).count()
}

#[tokio::test]
async fn what_is_too_long_is_made_shorter_once_and_goes_again() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    let item = w.say(thing, "refuse shorter prompt is too long\nsay Two").await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!((w.sent(item), w.notes(thing)), (Some(Sent::Taken), vec![SHORTENED]), "one line says what Nova did");
    assert!(open(&w).is_empty(), "nobody has to help");
    assert_eq!((times(folder.path(), "say shorten"), times(folder.path(), "start ")), (1, 1));
}

/// Then it is not the memory, so that stays. Only the person lets it begin without one, and the step that it had done is there
/// once.
#[tokio::test]
async fn what_is_still_too_long_after_that_takes_no_memory_by_itself() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    fs::write(folder.path().join("plays.json"), serde_json::json!({ GO_ON: "say Two" }).to_string()).unwrap();
    w.say(thing, "ran make => ok\nrefuse anew prompt is too long\nsay Two").await;
    let it = asks(&mut w, "This session is too long for Pretend").await;
    w.wait(300).await;
    assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![SHORTENED], 1), "it has its memory");
    assert_eq!(labels(&it), ["Retry", "Start fresh", "Leave it"]);
    assert_eq!(it.why, "If it starts fresh, it only keeps a summary of this session.");
    w.ok(w.press(it.id, 1)).await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!(w.notes(thing), [SHORTENED, FRESH]);
    assert_eq!((did(&w, thing, "make"), times(folder.path(), "refused ")), (1, 2));
    assert!(open(&w).is_empty());
    let about: Vec<_> = told(folder.path()).into_iter().filter(|it| it.starts_with("about ")).collect();
    assert!(about.len() == 2 && about[1].contains("say One") && about[1].contains("make"), "{about:?}");
}

/// Then it asks, and a press begins nothing of that again by itself.
#[tokio::test]
async fn what_nothing_helps_asks_and_a_press_goes_once() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    let item = w.say(thing, "refuse ever prompt is too long").await;
    let it = asks(&mut w, "This session is too long for Pretend").await;
    assert_eq!((times(folder.path(), "refused "), w.notes(thing)), (2, vec![SHORTENED]));
    assert_eq!(labels(&it), ["Send it again", "Start fresh", "Leave it"]);
    assert_eq!(w.sent(item), Some(Sent::NotSent), "nothing came of it");
    w.ok(w.press(it.id, 0)).await;
    w.until("it was asked once more", |_| times(folder.path(), "refused ") == 3).await;
    let it = asks(&mut w, "This session is too long for Pretend").await;
    w.wait(300).await;
    assert_eq!((times(folder.path(), "refused "), w.notes(thing).len()), (3, 1), "a press does no more than that");
    w.ok(w.press(it.id, 1)).await;
    w.until("it was asked without its memory", |_| times(folder.path(), "refused ") == 4).await;
    let it = asks(&mut w, "This session is too long for Pretend").await;
    assert_eq!((w.notes(thing), labels(&it)), (vec![SHORTENED, FRESH], vec!["Send it again", "Leave it"]), "once");
}

/// A long text in the message is what is too long, and that is what one can change.
#[tokio::test]
async fn a_message_that_is_too_long_by_itself_says_so_and_takes_no_memory() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, &format!("refuse ever prompt is too long\n\n{}", "a line of a log\n".repeat(3_000))).await;
    let it = asks(&mut w, "Your message is too long for Pretend").await;
    assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![SHORTENED], 1));
    assert_eq!(labels(&it), ["Send it again", "Start fresh", "Leave it"]);
}

/// What its agent opened for this message is refused after that, and would be again.
#[tokio::test]
async fn a_picture_that_its_agent_opened_itself_takes_no_memory() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, "read shots/till.png\nrefuse ever 400 Could not process image").await;
    let it = asks(&mut w, "Pretend couldn't read till.png").await;
    w.wait(300).await;
    assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![], 1));
    assert_eq!(labels(&it), ["Retry", "Start fresh", "Leave it"]);
}

/// Each agent has a memory of its own. One was too long and could not be made shorter now, and the person goes on with another.
#[tokio::test]
async fn what_was_too_long_for_one_agent_asks_nothing_of_another() {
    let (folder, _host, mut w, thing) = two().await;
    w.ok(Act::Pick { id: thing, pick: made() }).await;
    w.say(thing, "say Hello").await;
    w.ended(thing, 2).await;
    w.ok(Act::Pick { id: thing, pick: desk::pick("fine") }).await;
    fs::write(folder.path().join("shortens-not"), "Unable to connect to API").unwrap();
    let item = w.say(thing, "refuse again prompt is too long\nsay Two").await;
    w.until("it asks", |w| !w.busy(thing) && !open(w).is_empty()).await;
    w.ok(Act::SendAgainWith { item, pick: made() }).await;
    w.until("the answer", |w| w.words(thing).contains(&"Two") && !w.busy(thing)).await;
    assert_eq!(times(folder.path(), "say shorten"), 1, "only the first was asked for that");
    assert!(!w.notes(thing).contains(&"Made up started fresh with a summary."), "{:?}", w.notes(thing));
}

/// It got shorter in another way since, so nothing is due.
#[tokio::test]
async fn what_was_made_shorter_since_is_not_made_shorter_for_the_message() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    fs::write(folder.path().join("shortens-not"), "Unable to connect to API").unwrap();
    let item = w.say(thing, "refuse again prompt is too long\nsay Three").await;
    w.until("it asks", |w| !w.busy(thing) && !open(w).is_empty()).await;
    fs::remove_file(folder.path().join("shortens-not")).unwrap();
    w.say(thing, "shorten\nsay Two").await;
    w.until("it got shorter", |w| w.words(thing).contains(&"Two") && !w.busy(thing)).await;
    w.ok(Act::SendAgain { item }).await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two", "Three"] && !w.busy(thing)).await;
    assert_eq!(
        (w.notes(thing), times(folder.path(), "say shorten")),
        (vec![SHORTENED], 2),
        "once asked, once by itself"
    );
}

/// A server that it left running would end with it.
#[tokio::test]
async fn nothing_begins_fresh_by_itself_while_something_runs_behind() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, "behind npm run watch => it watches\nsay It runs").await;
    w.ended(thing, 2).await;
    w.say(thing, "refuse anew 400 tool_result without its tool_use\nsay Two").await;
    let it = asks(&mut w, "Pretend couldn't read this session's history").await;
    w.wait(300).await;
    assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![], 1));
    assert_eq!(labels(&it), ["Send it again", "Start fresh", "Leave it"]);
    let says =
        "If it starts fresh, it only keeps a summary of this session. What still runs for it in the background ends.";
    assert_eq!(it.why, says);
    w.ok(w.press(it.id, 1)).await;
    w.until("the answer", |w| w.words(thing).contains(&"Two") && !w.busy(thing)).await;
    assert_eq!(times(folder.path(), "start "), 2);
    assert_eq!(w.notes(thing)[0], FRESH, "and the talk says that the other stopped");
}

/// It waits for its plan, and the person put one for another agent before it. That one goes.
#[tokio::test]
async fn what_waits_for_its_plan_holds_up_nobody_who_can_go() {
    let (folder, _host, mut w, thing) = two().await;
    let file = folder.path().join("receipt.png");
    fs::write(&file, "no picture").unwrap();
    let (other, mut act) = desk::say(thing, "refuse again 400 Could not process image\nsay Three");
    if let Act::Say { files, .. } = &mut act {
        files.push(file.to_string_lossy().into());
    }
    w.ok(act).await;
    w.until("it came back", |w| w.sent(other) == Some(Sent::NotSent) && !w.busy(thing)).await;
    fs::write(folder.path().join("shortens-not"), "limit 60").unwrap();
    let first = w.say(thing, "refuse shorter prompt is too long\nsay Two").await;
    w.until("it waits for its plan", |w| w.thing(thing).waits_for_plan()).await;
    w.ok(Act::SendAgainWith { item: other, pick: made() }).await;
    w.ok(Act::Waiting { thing, does: DoWaiting::Order { items: vec![other, first] } }).await;
    w.until("the other answer", |w| w.words(thing) == ["One", "Three"]).await;
    w.wait(500).await;
    assert_eq!((w.sent(first), times(folder.path(), "say shorten")), (Some(Sent::Waiting), 1), "it still waits");
    assert!(w.thing(thing).waits_for_plan());
}

/// While one makes room, the person gives the message to another. That one begins with it at once.
#[tokio::test]
async fn a_switch_while_it_makes_room_waits_for_nothing() {
    let (folder, _host, mut w, thing) = two().await;
    fs::write(folder.path().join("shortens-long"), "").unwrap();
    w.say(thing, "refuse again prompt is too long\nsay Two").await;
    w.until("it makes room", |_| times(folder.path(), "say shorten") == 1).await;
    w.ok(Act::Switch { thing, pick: made() }).await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert!(w.notes(thing).iter().all(|it| !it.starts_with("Couldn't compact")), "{:?}", w.notes(thing));
    assert!(open(&w).is_empty());
}

/// Two messages that could not go, one after the other. What was done for the first is still known when that one goes.
#[tokio::test]
async fn each_message_that_could_not_go_keeps_what_was_done_for_it() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    fs::write(folder.path().join("shortens-not"), "Unable to connect to API").unwrap();
    let first = w.say(thing, "ran make => ok\nrefuse again prompt is too long\nsay Two").await;
    w.until("it asks", |w| !w.busy(thing) && !open(w).is_empty()).await;
    let other = w.say(thing, "refuse again maximum context length\nsay Three").await;
    w.until("both could not go", |w| !w.busy(thing) && w.sent(other) == Some(Sent::NotSent)).await;
    assert_eq!(w.sent(first), Some(Sent::NotSent));
    fs::remove_file(folder.path().join("shortens-not")).unwrap();
    w.ok(Act::SendAgain { item: first }).await;
    w.until("the answer", |w| w.words(thing).contains(&"Two") && !w.busy(thing)).await;
    let began =
        told(folder.path()).iter().filter(|it| it.contains("Your last turn broke off after you had begun")).count();
    assert_eq!((began, did(&w, thing, "make")), (1, 1), "it hears that it had begun");
}

/// The person makes one message of two that wait.
#[tokio::test]
async fn a_message_that_is_joined_to_another_brings_what_was_done_for_it() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    fs::write(folder.path().join("shortens-not"), "limit 0.1").unwrap();
    let first = w.say(thing, "ran make => ok\nrefuse again prompt is too long\nsay Two").await;
    w.until("it waits for its plan", |w| w.thing(thing).waits_for_plan()).await;
    fs::remove_file(folder.path().join("shortens-not")).unwrap();
    let other = w.say(thing, "say Three").await;
    w.ok(Act::Waiting { thing, does: DoWaiting::Join { item: first, with: other } }).await;
    w.until("the answer", |w| w.words(thing).contains(&"Two") && !w.busy(thing)).await;
    let told = told(folder.path());
    assert!(told.iter().any(|it| it.contains("Your last turn broke off after you had begun")), "{told:?}");
}

#[tokio::test]
async fn a_history_that_is_refused_begins_fresh_once() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, "refuse anew 400 tool_result without its tool_use\nsay Two").await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!((w.notes(thing), times(folder.path(), "say shorten")), (vec![FRESH], 0));
    w.say(thing, "refuse ever 400 tool_result without its tool_use").await;
    let it = asks(&mut w, "Pretend couldn't read this session's history").await;
    assert_eq!((labels(&it), times(folder.path(), "refused ")), (vec!["Send it again", "Leave it"], 3));
}

/// Not when a step has changed something: whoever asks again could do it twice.
#[tokio::test]
async fn an_answer_that_broke_off_is_asked_for_once_more_when_nothing_was_changed() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, "read a.txt\nrefuse again stream disconnected before completion\nsay Two").await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!(w.notes(thing), ["The response broke off. Nova asked again."]);
    w.say(thing, "ran make => ok\nrefuse ever stream disconnected before completion").await;
    let it = asks(&mut w, "The response broke off").await;
    assert_eq!((it.choices[0].label.as_str(), did(&w, thing, "make")), ("Resume", 1));
    assert_eq!(times(folder.path(), "refused ever"), 1);
}

/// What its tools of Nova did stands nowhere as a call, and it is done all the same.
#[tokio::test]
async fn an_answer_that_broke_off_after_a_tool_of_nova_is_not_asked_for_again() {
    let (_folder, _host, mut w, thing) = desk(Engine::start).await;
    let helper = serde_json::json!({"name": "Helper", "words": "wait"});
    w.say(thing, &format!("tool start {helper}\nrefuse again stream disconnected before completion\nsay Two")).await;
    w.until("the end of the turn", |w| w.ends(thing).len() > 1).await;
    w.wait(500).await;
    assert_eq!((w.ends(thing).len(), w.notes(thing)), (2, vec![]), "nothing was asked again");
    assert_eq!(w.things.values().filter(|it| it.name == "Helper").count(), 1);
}

#[tokio::test]
async fn one_that_says_nothing_is_asked_once_more_and_then_the_person() {
    let (folder, _host, mut w, thing) = desk(Engine::quick).await;
    w.say(thing, "refuse again\nsay Two").await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!(w.notes(thing), ["No response for a while. Nova asked again."]);
    w.say(thing, "refuse ever").await;
    let it = asks(&mut w, "No response for a while").await;
    assert_eq!((it.choices[0].label.as_str(), times(folder.path(), "refused ever")), ("Resume", 2));
}

/// That takes longer than an answer may stand still.
#[tokio::test]
async fn while_its_memory_is_made_shorter_it_may_be_silent_for_longer() {
    let (folder, _host, mut w, thing) = desk(Engine::quick).await;
    let long = folder.path().join("shortens-long");
    for (round, text) in ["full 62\nshorten\nsay Two", ""].into_iter().enumerate() {
        fs::write(&long, "").unwrap();
        if text.is_empty() {
            w.ok(Act::Shorten { thing }).await;
        } else {
            w.say(thing, text).await;
        }
        w.wait(1_200).await;
        assert!(w.busy(thing), "{round}: {:?} {:?}", w.ends(thing), w.notes(thing));
        fs::remove_file(&long).unwrap();
        w.until("it is through", |w| !w.busy(thing)).await;
        assert_eq!(w.notes(thing).len(), round + 1);
        assert!(w.notes(thing).iter().all(|it| *it == SHORTENED));
        w.say(thing, "full 62\nsay More").await;
        w.ended(thing, 3 + round).await;
    }
}

/// What was to be done is done by the next engine, and once.
#[tokio::test]
async fn it_goes_on_with_that_after_an_engine_that_ended_in_the_middle() {
    let (folder, mut host, mut w, thing) = desk(Engine::start).await;
    let long = folder.path().join("shortens-long");
    fs::write(&long, "").unwrap();
    w.say(thing, "refuse shorter prompt is too long\nsay Two").await;
    w.until("it makes room", |_| times(folder.path(), "say shorten") == 1).await;
    host.kill_and_start();
    fs::remove_file(&long).unwrap();
    w.until("the answer", |w| w.words(thing).contains(&"Two") && !w.busy(thing)).await;
    assert_eq!(w.words(thing), ["One", "Two"]);
    assert!(open(&w).is_empty());
}

/// A stop is a stop, also for what Nova would do by itself.
#[tokio::test]
async fn a_stop_while_it_makes_room_leaves_the_message_to_the_person() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    fs::write(folder.path().join("shortens-long"), "").unwrap();
    let item = w.say(thing, "refuse shorter prompt is too long\nsay Two").await;
    w.until("it makes room", |_| times(folder.path(), "say shorten") == 1).await;
    w.ok(Act::Stop { thing }).await;
    w.until("it rests", |w| !w.busy(thing)).await;
    w.wait(300).await;
    assert_eq!((w.words(thing), w.sent(item)), (vec!["One"], Some(Sent::NotSent)));
    assert_eq!((times(folder.path(), "refused "), times(folder.path(), "start ")), (1, 1));
    // It was not made shorter, so that is still the thing to do.
    fs::remove_file(folder.path().join("shortens-long")).unwrap();
    w.ok(Act::SendAgain { item }).await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    let notes = vec!["Couldn't compact memory: you stopped it", SHORTENED];
    assert_eq!((w.notes(thing), times(folder.path(), "start ")), (notes, 1));
}

/// Nobody knows then whether it is too long: what keeps it from that now is over in a while, and its memory is still there.
#[tokio::test]
async fn what_passes_keeps_it_from_making_room_and_takes_no_memory() {
    for why in
        ["Unable to connect to API", "API error (status 529) Overloaded", "401 OAuth token has expired", "limit 0.05"]
    {
        let (folder, _host, mut w, thing) = desk(Engine::start).await;
        fs::write(folder.path().join("shortens-not"), why).unwrap();
        let item = w.say(thing, "refuse shorter prompt is too long\nsay Two").await;
        w.until("it tried", |_| times(folder.path(), "say shorten") == 1).await;
        let waits = why.starts_with("limit");
        let stands =
            |w: &Window| if waits { w.thing(thing).waits_for_plan() } else { !w.busy(thing) && !open(w).is_empty() };
        w.until("it asks, or waits for that hour", stands).await;
        w.wait(300).await;
        assert_eq!(w.sent(item), Some(if waits { Sent::Waiting } else { Sent::NotSent }), "{why}");
        assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![], 1), "{why}: it has its memory");
        assert_eq!(times(folder.path(), "refused "), 1, "{why}: nobody asks for the same again");
        match w.ends(thing).last() {
            Some(Why::Limit { until: Some(_) }) => assert!(why.starts_with("limit"), "{why}"),
            Some(Why::Failed(words)) => assert!(!words.contains("too long"), "{why}: {words}"),
            other => panic!("{why}: {other:?}"),
        }
        fs::remove_file(folder.path().join("shortens-not")).unwrap();
        // At its hour it goes by itself.
        if !waits {
            w.ok(Act::SendAgain { item }).await;
        }
        w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
        assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![SHORTENED], 1), "{why}");
    }
}

/// It is too long for that as well, so only a memory of its own helps.
#[tokio::test]
async fn one_that_is_too_long_to_make_room_begins_fresh() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    fs::write(folder.path().join("shortens-not"), TOO_LONG_FOR_THAT).unwrap();
    w.say(thing, "refuse anew prompt is too long\nsay Two").await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![FRESH], 2));
}

/// One that says that it is short already has a good memory, and keeps it.
#[tokio::test]
async fn one_that_is_short_already_keeps_its_memory() {
    for says in ["Not enough messages to compact.", "Already compacted", "No messages to compact"] {
        let (folder, _host, mut w, thing) = desk(Engine::start).await;
        fs::write(folder.path().join("shortens-not"), says).unwrap();
        w.say(thing, "refuse anew prompt is too long\nsay Two").await;
        asks(&mut w, "This session is too long for Pretend").await;
        w.wait(300).await;
        assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![], 1), "{says}");
    }
}

/// By now another account is signed in, and that one is told nothing of this session. Without its memory it could only say so.
#[tokio::test]
async fn nothing_begins_fresh_by_itself_when_another_account_would_be_told_of_it() {
    for (now, refuses) in [("kim", "400 tool_result without its tool_use"), ("", "prompt is too long")] {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("accounts")).unwrap();
        fs::write(folder.path().join("whose"), "ada").unwrap();
        let _host = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        let thing = w.thread().await;
        w.look_at(thing).await;
        w.say(thing, "full 62\nsay One").await;
        w.ended(thing, 1).await;
        w.wait(200).await;
        fs::write(folder.path().join("whose"), now).unwrap();
        fs::write(folder.path().join("shortens-not"), TOO_LONG_FOR_THAT).unwrap();
        w.say(thing, &format!("refuse ever {refuses}")).await;
        w.until("it asks", |w| !w.busy(thing) && !open(w).is_empty()).await;
        w.wait(300).await;
        assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![], 1), "{refuses}");
        let Some(Why::Failed(words)) = w.ends(thing).pop() else { panic!("{:?}", w.ends(thing)) };
        assert!(!words.contains("account"), "{words}");
        assert_eq!(labels(open(&w)[0]), ["Send it again", "Leave it"], "nor does it offer that");
    }
}

/// The person put another one before it, or wants that one now. What its agent had begun with goes first all the same.
#[tokio::test]
async fn what_goes_again_stands_before_all_that_wait() {
    for now in [false, true] {
        let (folder, _host, mut w, thing) = desk(Engine::start).await;
        let long = folder.path().join("shortens-long");
        fs::write(&long, "").unwrap();
        let first = w.say(thing, "ran make => ok\nrefuse shorter prompt is too long\nsay Two").await;
        w.until("it makes room", |_| times(folder.path(), "say shorten") == 1).await;
        let other = w.say(thing, "say Three").await;
        if now {
            w.ok(Act::SendNow { item: other }).await;
        } else {
            w.ok(Act::Waiting { thing, does: DoWaiting::Order { items: vec![other, first] } }).await;
        }
        fs::remove_file(&long).unwrap();
        w.until("both answers", |w| w.words(thing).len() == 3 && !w.busy(thing)).await;
        assert_eq!((w.words(thing), w.notes(thing)), (vec!["One", "Two", "Three"], vec![SHORTENED]), "now: {now}");
        assert_eq!(did(&w, thing, "make"), 1, "now: {now}");
    }
}

#[tokio::test]
async fn a_sign_in_that_expired_says_so_and_offers_to_sign_in() {
    let (_folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, "fail 401 OAuth token has expired for somebody@example.com").await;
    let it = asks(&mut w, "Your Pretend sign-in expired").await;
    assert_eq!(it.choices[0].label, "Sign in");
    assert_eq!(w.ends(thing)[1], Why::Failed("Your Pretend sign-in expired.".into()));
}

#[tokio::test]
async fn whatever_else_it_says_stands_there_without_addresses_keys_and_accounts() {
    let (_folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, "fail It broke for somebody@example.com at https://api.example.com/v1 with sk-abcdef123456").await;
    let it = asks(&mut w, "The agent couldn't continue").await;
    assert_eq!((it.why.as_str(), it.choices[0].label.as_str()), ("It broke for *** at *** with ***", "Retry"));
}

/// Sessions with helpers, and every third request is refused for some reason, at the start of its turn or after a step.
/// Another storm: `NOVA_SEED=7 cargo nextest run -p nova-host -E 'test(every_third_request)'`.
#[tokio::test]
async fn while_every_third_request_is_refused_all_is_answered_once_and_no_step_is_done_twice() {
    const MANY: usize = 14;
    let seed = std::env::var("NOVA_SEED").ok().and_then(|it| it.parse().ok()).unwrap_or(1_u64);
    let mut luck = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut luck = |most: u64| {
        luck ^= luck << 13;
        luck ^= luck >> 7;
        luck ^= luck << 17;
        luck % most
    };
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let (mut threads, mut refused) = (vec![], 0);
    for _ in 0..3 {
        let thing = w.thread().await;
        w.look_at(thing).await;
        threads.push(thing);
    }
    let mut refuses = |key: &str| {
        if luck(3) > 0 {
            return String::new();
        }
        refused += 1;
        match luck(4) {
            0 => "full 62\nrefuse shorter prompt is too long\n".into(),
            1 => "full 62\nrefuse shorter maximum context length\n".into(),
            // Only what changed nothing goes again after these, so they stand before the step.
            2 => "first refuse anew 400 tool_result without its tool_use\n".into(),
            _ => format!("first refuse again stream disconnected before completion {key}\n"),
        }
    };
    for n in 0..MANY {
        for (at, thing) in threads.iter().enumerate() {
            let key = format!("{at}-{n}");
            let (before, step) = (refuses(&key), format!("ran make-{key} => ok\n"));
            let begins = match before.strip_prefix("first ") {
                Some(before) => format!("{before}{step}"),
                None => format!("{step}{before}"),
            };
            let helper = if n % 5 == 2 {
                let before = refuses(&format!("h{key}"));
                let words = format!("{}say Helped {key}", before.strip_prefix("first ").unwrap_or(&before));
                format!("tool start {}\n", serde_json::json!({"name": format!("Helper {key}"), "words": words}))
            } else {
                String::new()
            };
            w.say(*thing, &format!("{begins}{helper}say Done {key}")).await;
        }
    }
    let words = |w: &Window| w.things.values().flat_map(|it| w.words(it.id)).map(str::to_owned).collect::<Vec<_>>();
    let done = |w: &Window| words(w).iter().filter(|it| it.starts_with("Done ")).count();
    // What runs behind for an agent keeps its memory, and the message comes back. The person lets it begin anew. Once another
    // one went through, that card is gone, and the message has its own button.
    let back = |w: &Window| {
        let is = |it: &&Item| matches!(&it.body, Body::Said(said) if said.sent == Sent::NotSent);
        threads.iter().find_map(|it| w.all(*it).find(is).map(|it| it.id))
    };
    let rests = |w: &Window| threads.iter().all(|it| !w.busy(*it));
    let over = |w: &Window| done(w) >= MANY * threads.len();
    loop {
        let asks = |w: &Window| !open(w).is_empty() || back(w).is_some();
        w.until("all answers, or it asks", |w| rests(w) && (over(w) || asks(w))).await;
        if open(&w).is_empty() {
            // Nova looks at what runs before it asks.
            w.wait(500).await;
        }
        if let Some((id, offers)) = open(&w).first().map(|it| (it.id, labels(it).join(", "))) {
            assert_eq!(offers, "Send it again, Start fresh, Leave it", "seed {seed}");
            w.ok(w.press(id, 1)).await;
            w.until("it goes", |w| open(w).iter().all(|it| it.id != id)).await;
        } else if let Some(item) = back(&w) {
            w.ok(Act::SendAgain { item }).await;
            w.until("it goes", |w| w.sent(item) != Some(Sent::NotSent)).await;
        } else {
            break;
        }
    }
    assert!(refused > 9, "seed {seed}: only {refused} were refused");
    for (at, thing) in threads.iter().enumerate() {
        for n in 0..MANY {
            let (answer, step) = (format!("Done {at}-{n}"), format!("make-{at}-{n}"));
            assert_eq!(words(&w).iter().filter(|it| **it == answer).count(), 1, "seed {seed}: {answer}");
            assert_eq!(did(&w, *thing, &step), 1, "seed {seed}: {step}");
        }
    }
    let asked: Vec<_> = open(&w).iter().map(|it| (&it.title, &it.why)).collect();
    assert!(asked.is_empty(), "seed {seed}: nobody has to help: {asked:?}");
}

/// A room is made shorter too. It never begins fresh by itself, for each of those in it would be told another beginning.
#[tokio::test]
async fn a_room_is_made_shorter_and_never_begins_fresh_by_itself() {
    use nova_model::rooms::{May, See};
    let (house, mut owner) = house::House::new().await;
    let thing = house.thread;
    let (_, mut ada) = house.guest(&mut owner, May::Write, See::All, "Ada").await;
    assert_eq!(owner.says(thing, "@agent\nfull 62\nshorten All of it, in short\nsay One").await, Outcome::Ok);
    ada.until_said("One").await;
    let starts = || house.log().lines().filter(|it| it.starts_with("start ")).count();
    let before = starts();
    assert_eq!(owner.says(thing, "@agent\nrefuse ever prompt is too long\nsay Two").await, Outcome::Ok);
    let fails = |s: &house::Seat| {
        s.items().iter().any(|it| matches!(&it.body, Body::Ended(it) if it.reason.is_some() && it.goes_on.is_none()))
    };
    owner.until("it asks", fails).await;
    assert_eq!(starts(), before, "{}", house.log());
    let noted = |s: &house::Seat| {
        let says = |it: &Item| matches!(&it.body, Body::Compacted(it) if it.says == "All of it, in short");
        s.items().iter().any(says)
    };
    assert!(
        noted(&owner) && !noted(&ada),
        "whose session it is can open what its program noted, a guest never gets it"
    );
}

/// What its program noted before somebody came is not for the one who is asked there now.
#[tokio::test]
async fn what_was_noted_before_a_guest_came_is_told_to_nobody_in_the_room() {
    use nova_model::rooms::{May, See};
    let (house, mut owner) = house::House::new().await;
    let thing = house.thread;
    let long = "word ".repeat(1_500);
    for n in 0..3 {
        assert_eq!(owner.says(thing, &format!("say First {n} {long}")).await, Outcome::Ok);
        owner
            .until("the answer", |s| {
                s.talk().iter().any(|it| it.0.is_none() && it.1.starts_with(&format!("First {n}")))
            })
            .await;
        owner.until_over().await;
    }
    assert_eq!(owner.says(thing, "full 62\nshorten The boss wants five\nsay One").await, Outcome::Ok);
    owner.until_said("One").await;
    owner.until_over().await;
    for n in 0..8 {
        assert_eq!(owner.says(thing, &format!("say Then {n} {long}")).await, Outcome::Ok);
        owner
            .until("the answer", |s| s.talk().iter().any(|it| it.0.is_none() && it.1.starts_with(&format!("Then {n}"))))
            .await;
        owner.until_over().await;
    }
    let (_, mut ada) = house.guest(&mut owner, May::Write, See::All, "Ada").await;
    assert_eq!(owner.says(thing, "@agent\nsay Two").await, Outcome::Ok);
    ada.until_said("Two").await;
    let log = house.log();
    let told = &log[log.rfind("start ").unwrap()..];
    assert!(told.contains("Here are its first message"), "a new one was told of it: {told}");
    assert!(!told.contains("what the last agent noted"), "{told}");
}

/// Whose account it is, what it pays for and until when is the owner's.
#[tokio::test]
async fn a_guest_reads_one_neutral_line_when_the_account_is_the_reason() {
    use nova_model::rooms::{May, See};
    let (house, mut owner) = house::House::new().await;
    let thing = house.thread;
    let (_, mut ada) = house.guest(&mut owner, May::Write, See::All, "Ada").await;
    for does in [
        "fail 401 OAuth token has expired",
        "fail There's an issue with the selected model (big)",
        "fail This session was started with one, and this run would send its history using another.",
        "limit 60",
    ] {
        assert_eq!(owner.says(thing, &format!("@agent\n{does}")).await, Outcome::Ok);
        let ends = |s: &house::Seat| -> Vec<Why> {
            s.items()
                .into_iter()
                .filter_map(|it| if let Body::Ended(it) = it.body { Some(it.why) } else { None })
                .collect()
        };
        let before = ends(&ada).len();
        ada.until(does, |s| ends(s).len() > before || ends(s).last().is_some_and(|it| *it != Why::Done)).await;
        let why = ends(&ada).pop().unwrap();
        assert_eq!(why, Why::Failed("The agent couldn't continue.".into()), "{does}");
        owner.until("its end", |s| ends(s).last().is_some_and(|it| *it != why)).await;
    }
    assert_eq!(owner.says(thing, "@agent\nfail It broke in the middle").await, Outcome::Ok);
    ada.until("the last one", |s| s.all().contains("It broke in the middle")).await;
}

/// Until when it waits, and what keeps its agent from making room, is the owner's.
#[tokio::test]
async fn a_guest_hears_only_that_it_waits_or_that_it_could_not() {
    use nova_model::rooms::{May, See};
    let (house, mut owner) = house::House::new().await;
    let thing = house.thread;
    let (_, mut ada) = house.guest(&mut owner, May::Write, See::All, "Ada").await;
    let notes = |s: &house::Seat| -> Vec<String> {
        s.items().into_iter().filter_map(|it| if let Body::Note(it) = it.body { Some(it) } else { None }).collect()
    };
    assert_eq!(owner.says(thing, "@agent\nfull 62\nsay One").await, Outcome::Ok);
    ada.until_said("One").await;
    owner.until_over().await;
    fs::write(house.folder.path().join("shortens-not"), "You're signed out. Run /login").unwrap();
    owner.does(Act::Shorten { thing }).await;
    owner.until("why not", |s| notes(s).iter().any(|it| it.contains("signed out"))).await;
    ada.until("that it could not", |s| !notes(s).is_empty()).await;
    assert_eq!(notes(&ada), ["Couldn't compact memory."]);
    assert_eq!(owner.says(thing, "@agent\nlimit 60").await, Outcome::Ok);
    let limit = |s: &house::Seat| {
        let of = |it: &Row| matches!(it, Row::Thing(it) if it.id == thing && it.limit.is_some());
        s.heard.iter().any(|it| matches!(it, Down::Rows { rows, .. } if rows.iter().any(of)))
    };
    owner.until("its limit", limit).await;
    assert_eq!(owner.says(thing, "say The end").await, Outcome::Ok);
    ada.until("what came after it", |s| s.all().contains("say The end")).await;
    assert!(!limit(&ada), "the hour is the owner's");
}

/// The one in the message would be refused anew too, so only the person can help. One from before goes with the history.
#[tokio::test]
async fn a_picture_that_is_refused_begins_fresh_only_when_it_lies_further_back() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    let file = folder.path().join("receipt.png");
    fs::write(&file, "no picture").unwrap();
    let (_, mut act) = desk::say(thing, "refuse ever 400 Could not process image");
    if let Act::Say { files, .. } = &mut act {
        files.push(file.to_string_lossy().into());
    }
    w.ok(act).await;
    let it = asks(&mut w, "Pretend couldn't read receipt.png").await;
    assert_eq!(labels(&it), ["Send it again", "Leave it"], "it would be refused anew, too");
    assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![], 1));
    w.say(thing, "refuse anew 400 Could not process image\nsay Two").await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!(w.notes(thing), [FRESH]);
}

/// However often that comes, nobody knows whether it helps to take its memory. The second time in a row the person can.
#[tokio::test]
async fn what_keeps_it_from_making_room_for_no_known_reason_never_takes_its_memory() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    fs::write(folder.path().join("shortens-not"), "Error during compaction: it broke").unwrap();
    let item = w.say(thing, "refuse anew prompt is too long\nsay Two").await;
    for nth in 1..=3 {
        w.until("it tried", |_| times(folder.path(), "say shorten") == nth).await;
        w.until("it asks", |w| !w.busy(thing) && !open(w).is_empty()).await;
        w.wait(300).await;
        assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![], 1), "{nth}: it has its memory");
        assert_eq!(w.ends(thing).last(), Some(&Why::Failed("Error during compaction: it broke".into())));
        let offers = labels(open(&w)[0]).contains(&"Start fresh");
        assert_eq!((offers, w.sent(item)), (nth > 1, Some(Sent::NotSent)), "{nth}");
        if nth < 3 {
            w.ok(Act::SendAgain { item }).await;
        }
    }
    w.ok(w.press(open(&w)[0].id, 1)).await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!((w.notes(thing), times(folder.path(), "start ")), (vec![FRESH], 2));
}

/// The person took the message back. What they press then is about the memory alone, and takes none of it away.
#[tokio::test]
async fn a_press_to_make_room_after_the_message_was_taken_back_begins_nothing_fresh() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    fs::write(folder.path().join("shortens-long"), "").unwrap();
    w.say(thing, "refuse shorter prompt is too long\nsay Two").await;
    w.until("it makes room", |_| times(folder.path(), "say shorten") == 1).await;
    w.ok(Act::Stop { thing }).await;
    w.until("it rests", |w| !w.busy(thing)).await;
    fs::remove_file(folder.path().join("shortens-long")).unwrap();
    fs::write(folder.path().join("shortens-not"), "Not enough messages to compact.").unwrap();
    w.ok(Act::Shorten { thing }).await;
    w.until("it says why not", |w| w.notes(thing).len() == 2 && !w.busy(thing)).await;
    assert!(w.notes(thing).iter().all(|it| it.starts_with("Couldn't compact memory: ")), "{:?}", w.notes(thing));
    w.say(thing, "say Three").await;
    w.ended(thing, w.ends(thing).len() + 1).await;
    assert_eq!(times(folder.path(), "start "), 1);
}
