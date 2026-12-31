//! Which model answers in a thread, when nobody chose one: only its program knows.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;

fn answers(w: &Window, thing: ThingId) -> Option<Pick> {
    w.thing(thing).answers.clone()
}

/// Which model gave each answer.
fn gave(w: &Window, thing: ThingId) -> Vec<Option<String>> {
    w.all(thing).filter_map(|i| if let Body::Ended(e) = &i.body { Some(e.model.clone()) } else { None }).collect()
}

#[tokio::test]
async fn a_thread_says_which_model_answers_and_when_that_changes() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let nobody = Pick { agent: "pretend".into(), model: None, effort: None };
    let thing = w.thread_with(nobody.clone()).await;
    assert_eq!(answers(&w, thing), None, "nobody has said anything yet");
    w.say(thing, "say Hello").await;
    w.ended(thing, 1).await;
    assert_eq!(answers(&w, thing), Some(pick("fine")), "said when it began");
    // Claude Code only says it with its first words, and it can go on with another one.
    w.say(thing, "answers claude-sonnet-5-6\nwait").await;
    w.until("the other one", |w| answers(w, thing) == Some(pick("claude-sonnet-5-6"))).await;
    assert!(w.busy(thing));
    let Kind::Thread { pick: chosen } = &w.thing(thing).kind else { panic!() };
    assert_eq!(chosen, &Some(nobody), "what the person chose is still theirs: nothing");
    host.kill_and_start();
    // What was cut off keeps the name of who gave it, and who goes on with it says their own.
    w.ended(thing, 3).await;
    assert_eq!(answers(&w, thing), Some(pick("fine")));
    assert_eq!(gave(&w, thing), ["fine", "claude-sonnet-5-6", "fine"].map(|name| Some(name.into())));
}

/// One that says nothing about it takes nothing away.
#[tokio::test]
async fn a_name_without_letters_is_none() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "answers\nsay Hello").await;
    w.ended(thing, 1).await;
    assert_eq!(answers(&w, thing), Some(pick("fine")));
}
