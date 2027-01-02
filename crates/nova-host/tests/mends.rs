//! A request that its model refused: what Nova does about it by itself, each thing once, and what it asks then.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{Engine, Window, told};
use nova_model::*;
use std::{fs, path::Path};

const GO_ON: &str = "Go on where you stopped.";
const FRESH: &str = "Pretend started fresh with a summary.";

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

/// It goes on with a summary, and the step that it had done is there once.
#[tokio::test]
async fn what_is_still_too_long_begins_fresh_once_and_does_no_step_twice() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, "ran make => ok\nrefuse anew prompt is too long\nsay Two").await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!(w.notes(thing), [SHORTENED, FRESH]);
    assert_eq!((did(&w, thing, "make"), times(folder.path(), "refused ")), (1, 2));
    assert!(open(&w).is_empty());
    let about: Vec<_> = told(folder.path()).into_iter().filter(|it| it.starts_with("about ")).collect();
    assert!(about.len() == 2 && about[1].contains("say One") && about[1].contains("make"), "{about:?}");
}

/// Then it asks, and a press begins nothing of that anew.
#[tokio::test]
async fn what_nothing_helps_asks_and_a_press_goes_once() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    let refuses = "refuse ever prompt is too long";
    fs::write(folder.path().join("plays.json"), serde_json::json!({ GO_ON: refuses }).to_string()).unwrap();
    w.say(thing, refuses).await;
    let it = asks(&mut w, "This session is too long for Pretend").await;
    assert_eq!((times(folder.path(), "refused "), w.notes(thing)), (3, vec![SHORTENED, FRESH]));
    assert_eq!(it.choices[0].label, "Retry");
    w.ok(w.press(it.id, 0)).await;
    w.until("it was asked once more", |_| times(folder.path(), "refused ") == 4).await;
    w.until("it asks again", |w| !w.busy(thing) && !open(w).is_empty()).await;
    w.wait(300).await;
    assert_eq!((times(folder.path(), "refused "), w.notes(thing).len()), (4, 2), "a press does no more than that");
}

#[tokio::test]
async fn a_history_that_is_refused_begins_fresh_once() {
    let (folder, _host, mut w, thing) = desk(Engine::start).await;
    w.say(thing, "refuse anew 400 tool_result without its tool_use\nsay Two").await;
    w.until("the answer", |w| w.words(thing) == ["One", "Two"] && !w.busy(thing)).await;
    assert_eq!((w.notes(thing), times(folder.path(), "say shorten")), (vec![FRESH], 0));
    w.say(thing, "refuse ever 400 tool_result without its tool_use").await;
    let it = asks(&mut w, "Pretend couldn't read this session's history").await;
    assert_eq!((it.choices[0].label.as_str(), times(folder.path(), "refused ")), ("Retry", 3));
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
    let it = asks(&mut w, "The agent could not go on").await;
    assert_eq!((it.why.as_str(), it.choices[0].label.as_str()), ("It broke for *** at *** with ***", "Retry"));
}
