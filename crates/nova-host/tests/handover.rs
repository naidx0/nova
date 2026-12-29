//! Another agent goes on with a long session, and nobody has to explain anything again.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_model::*;
use nova_store::{Keep, Store};
use std::{path::Path, sync::Arc, time::Duration};

/// What whoever goes on has to know, and the words by which one sees that it does.
const FACTS: [(&str, &str); 8] = [
    ("the task", "Build a shop for tulips"),
    ("what the person never wants", "never touch the folder legacy"),
    ("what was asked and answered", "answer: Only in cash"),
    ("what the person decided in between", "SQLite and not Postgres"),
    ("the file that it changed", "shop/cart.rs"),
    ("the test that is red", "left: 3, right: 4"),
    ("the server that runs on", "npm start"),
    ("what was said last", "The cart adds up wrong when it is empty"),
];

fn lacks(knows: &str) -> Vec<&'static str> {
    FACTS.iter().filter(|(_, words)| !knows.contains(words)).map(|(what, _)| *what).collect()
}

/// 400 entries and 200 KB, with what matters at its beginning, in its middle and near its end.
fn long_session(folder: &Path) -> ThingId {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let (thing, workspace) = (ThingId::new(), WorkspaceId::new());
    let mine = |text: &str| {
        Body::Said(Said {
            by: Who::Me,
            text: text.into(),
            files: vec![],
            pick: Some(pick_of("a")),
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
        })
    };
    let words = |text: String| Body::Words { text, done: true };
    let asked = Ask {
        id: AskId::new(),
        kind: AskKind::Choice {
            options: ["By card", "Only in cash"].map(|it| Choice { label: it.into(), note: String::new() }).into(),
            many: false,
            free: true,
        },
        text: "How do people pay?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: Wants::Word,
        state: AskState::Answered(Answer::Picked(vec![1])),
    };
    let wrote = Call {
        tool: Tool::Write,
        target: "shop/cart.rs".into(),
        state: CallState::Done,
        changes: Some(Changes { files: 1, added: 12, removed: 3 }),
        ..Call::default()
    };
    let red = Call {
        tool: Tool::Run,
        target: "cargo test cart".into(),
        out: "assertion failed\n  left: 3, right: 4".into(),
        state: CallState::Failed,
        ..Call::default()
    };
    store
        .write(Keep::Disk, |w| {
            w.put_workspace(Workspace::new(workspace, "Work".into(), None, 1))?;
            let kind = Kind::Thread { pick: Some(pick_of("a")) };
            w.put_thing(Thing::new(thing, workspace, kind, "Tulips".into(), 1))?;
            for n in 0..400 {
                let body = match n {
                    0 => mine("Build a shop for tulips."),
                    3 => mine("And never touch the folder legacy, others work in it."),
                    6 => Body::Ask(asked.clone()),
                    200 => mine("SQLite and not Postgres."),
                    280 => Body::Call(wrote.clone()),
                    300 => Body::Call(red.clone()),
                    399 => words("The cart adds up wrong when it is empty.".into()),
                    n => words(format!("Step {n}. {}", "I look at the next part of it. ".repeat(16))),
                };
                w.add(thing, ItemId::new(), None, body)?;
            }
            Ok(())
        })
        .unwrap();
    thing
}

async fn says(w: &mut Window, thing: ThingId, text: &str, agent: &str) {
    let act = Act::Say {
        thing,
        item: ItemId::new(),
        text: text.into(),
        files: vec![],
        pick: Some(pick_of(agent)),
        how: How::Next,
    };
    w.ok(act).await;
}

/// Takes the next message and answers it. Gives what it was told with it.
async fn takes(p: &mut Program, answer: &str) -> String {
    let told = p.hear().await;
    let Tell::Say { key, before, text, .. } = told else { panic!("not a message: {told:?}") };
    p.tell(Event::Began(Some(key.clone()))).await;
    p.words(&key, answer).await;
    p.end(key, Why::Done).await;
    if before.is_empty() { text } else { format!("{before}\n\n{text}") }
}

async fn until_said(w: &mut Window, thing: ThingId, words: &str) {
    w.until(words, |w| !w.busy(thing) && w.words(thing).iter().any(|it| it.contains(words))).await;
}

/// `a` left a server running, and `b` goes on. Gives what `b` was told besides its messages, and in the first of them.
async fn hands_over(folder: &Path, thing: ThingId) -> (Here, Window, Program, String) {
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
    let host = Here::start(folder, &[&a, &b]);
    let mut w = Window::open(folder);
    w.look_at(thing).await;
    says(&mut w, thing, "Start it", "a").await;
    let mut first = of_a.next().await;
    first.tell(Event::Left(1, vec!["npm start".into()])).await;
    takes(&mut first, "It runs.").await;
    until_said(&mut w, thing, "It runs.").await;
    says(&mut w, thing, "Go on", "b").await;
    let mut next = of_b.next().await;
    let told = takes(&mut next, "I mend the cart.").await;
    until_said(&mut w, thing, "I mend the cart.").await;
    (host, w, next, told)
}

#[tokio::test]
async fn whoever_goes_on_with_a_long_session_knows_what_matters_in_it() {
    let folder = tempfile::tempdir().unwrap();
    let thing = long_session(folder.path());
    let (_host, _w, next, told) = hands_over(folder.path(), thing).await;
    assert_eq!(lacks(&format!("{}\n{told}", next.about)), Vec::<&str>::new());
}

/// A program keeps in its own session what it was told in messages. What stands beside them at its start it has only until
/// it ends: that is told anew each time.
#[tokio::test]
async fn it_still_knows_that_after_nova_was_started_again() {
    let folder = tempfile::tempdir().unwrap();
    let thing = long_session(folder.path());
    let (host, w, next, told) = hands_over(folder.path(), thing).await;
    drop((host, w, next));
    let (b, mut of_b): (Arc<Puppet>, _) = Puppet::new("b", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&b]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    says(&mut w, thing, "And now?", "b").await;
    let mut again = of_b.next().await;
    assert_eq!(again.resume.as_deref(), Some("b-talk"), "it goes on in its own session");
    let then = takes(&mut again, "It is done.").await;
    let mut knows = [told.as_str(), &again.about, &then].join("\n");
    assert!(then.ends_with("And now?"), "{then}");
    assert!(!then.contains("Build a shop"), "it has that already: {then}");
    // What ran ended with the Nova that started it.
    knows += "npm start";
    assert_eq!(lacks(&knows), Vec::<&str>::new());
}

/// `a` was told the task, and `b` is to go on. Gives the program of `b` before it hears anything.
async fn begins(folder: &Path) -> (Here, Window, ThingId, Program) {
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
    let host = Here::start(folder, &[&a, &b]);
    let mut w = Window::open(folder);
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "Build a shop for tulips").await;
    takes(&mut of_a.next().await, "It stands.").await;
    until_said(&mut w, thing, "It stands.").await;
    says(&mut w, thing, "Go on", "b").await;
    let next = of_b.next().await;
    (host, w, thing, next)
}

#[tokio::test]
async fn what_was_said_before_is_told_once_and_is_not_what_the_person_wrote() {
    let folder = tempfile::tempdir().unwrap();
    let (_host, mut w, thing, mut next) = begins(folder.path()).await;
    let first = takes(&mut next, "I go on.").await;
    assert!(first.starts_with("Session: ") && first.contains("Nova tells you"), "{first}");
    assert!(first.contains("Person: Build a shop for tulips") && first.ends_with("\n\nGo on"), "{first}");
    until_said(&mut w, thing, "I go on.").await;
    let said = |it: &&Item| matches!(&it.body, Body::Said(said) if said.text.contains("Nova tells you"));
    assert!(!w.all(thing).any(|it| said(&it)), "the talk shows it as words of the person");
    says(&mut w, thing, "And a till", "b").await;
    assert_eq!(takes(&mut next, "It has one.").await, "And a till");
}

/// Nobody knows whether it got there, and without it the next one knows nothing.
#[tokio::test]
async fn what_was_said_before_is_told_again_when_nova_ended_before_anybody_took_it() {
    let folder = tempfile::tempdir().unwrap();
    let (host, w, thing, mut next) = begins(folder.path()).await;
    assert!(matches!(next.hear().await, Tell::Say { .. }));
    drop((host, w, next));
    let (b, mut of_b) = Puppet::new("b", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&b]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    says(&mut w, thing, "Are you there?", "b").await;
    let told = takes(&mut of_b.next().await, "Yes.").await;
    assert!(told.contains("Person: Build a shop for tulips"), "{told}");
}

#[tokio::test]
async fn a_command_stands_first_and_the_message_after_it_brings_what_was_said_before() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "Build a shop for tulips").await;
    takes(&mut of_a.next().await, "It stands.").await;
    until_said(&mut w, thing, "It stands.").await;
    says(&mut w, thing, "/review all", "b").await;
    let mut next = of_b.next().await;
    assert_eq!(takes(&mut next, "Looks good.").await, "/review all");
    until_said(&mut w, thing, "Looks good.").await;
    says(&mut w, thing, "Go on", "b").await;
    let then = takes(&mut next, "I go on.").await;
    assert!(then.contains("Person: Build a shop for tulips") && then.ends_with("\n\nGo on"), "{then}");
}
