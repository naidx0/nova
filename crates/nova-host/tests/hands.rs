//! What an agent hears that goes on where another one was, or that begins fresh: as much as its model can take, the words of
//! the person first, files by their paths, and what the one before it noted.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{Engine, Window, pick, told};
use nova_model::*;
use std::{fs, path::Path};

const GOT: &str = "Made up got a summary of this session.";

async fn desk() -> (tempfile::TempDir, Engine, Window) {
    let folder = tempfile::tempdir().unwrap();
    let all = serde_json::json!([{"name": "made", "label": "Made up", "version": "1", "signed_in": true}]);
    fs::write(folder.path().join("agents.json"), all.to_string()).unwrap();
    let host = Engine::start(folder.path());
    let w = Window::open(folder.path());
    (folder, host, w)
}

fn made(model: &str) -> Pick {
    Pick { agent: "made".into(), ..pick(model) }
}

async fn say_as(w: &mut Window, thing: ThingId, text: &str, pick: Pick) {
    let (_, mut act) = desk::say(thing, text);
    if let Act::Say { pick: to, .. } = &mut act {
        *to = Some(pick);
    }
    w.ok(act).await;
}

/// Much more than fits: 60 times 4,000 letters, and a file in each tenth turn.
async fn long(w: &mut Window) -> ThingId {
    let thing = w.thread().await;
    w.look_at(thing).await;
    w.say(thing, "say The till has to round up").await;
    w.ended(thing, 1).await;
    for n in 0..60 {
        let edits = if n % 10 == 0 { format!("edit till-{n}.txt round\n") } else { String::new() };
        w.say(thing, &format!("{edits}say Answer {n} {}", "word ".repeat(800))).await;
        w.ended(thing, n + 2).await;
    }
    thing
}

const SENTENCE: &str = "Always round the till to five.";

async fn remember(w: &mut Window) -> MemoryId {
    let id = MemoryId::new();
    w.ok(Act::Remember { id, text: SENTENCE.into(), folder: None, at: None }).await;
    id
}

/// An older Nova told each session what is remembered. Today only Nova's own hears it, and such a session knows it still.
fn had_heard(folder: &Path, when: &str, thing: ThingId, id: MemoryId) {
    let wording = uuid::Uuid::new_v5(&id.0, SENTENCE.as_bytes());
    let mut store = nova_store::Store::open(&folder.join("nova.db")).unwrap();
    let heard = serde_json::json!({"pretend": [wording]});
    store.write(nova_store::Keep::Disk, |w| w.keep(when, thing.0, Some(&heard))).unwrap();
}

/// What the last program that began was told of the session: at its start, and with its message.
fn heard(folder: &Path) -> (String, String) {
    let mut all = told(folder);
    all.drain(..all.iter().rposition(|it| it.starts_with("start ")).unwrap());
    let of = |begins: &str| all.iter().rev().find_map(|it| it.strip_prefix(begins)).unwrap_or_default().to_owned();
    (of("about "), of("missed "))
}

fn said_before(text: &str) -> usize {
    text.find("This is what was said in this session before you came in.").map_or(0, |at| text.len() - at)
}

/// A quarter of what its model holds, and not on the command line, which ends at 32,767 letters on Windows.
#[tokio::test]
async fn a_large_model_is_told_more_and_a_small_one_less() {
    let (folder, _host, mut w) = desk().await;
    for (model, holds) in [("fine", 1_000_000), ("slow", 16_000)] {
        fs::write(folder.path().join("go"), "").unwrap();
        let other = w.thread_with(made(model)).await;
        w.look_at(other).await;
        say_as(&mut w, other, &format!("full 1 {holds}\nsay Known"), made(model)).await;
        w.ended(other, 1).await;
    }
    for (model, least, most) in [("fine", 80 << 10, 98 << 10), ("slow", 9 << 10, 13 << 10)] {
        let thing = long(&mut w).await;
        say_as(&mut w, thing, "say I go on", made(model)).await;
        w.ended(thing, 62).await;
        let (about, missed) = heard(folder.path());
        let many = said_before(&about).max(said_before(&missed));
        assert!(
            (least..most).contains(&many),
            "{model}: {} at its start, {} with its message",
            about.len(),
            missed.len()
        );
        assert!(about.len() < 32_000, "{model}: {}", about.len());
        let all = about + &missed;
        assert!(all.contains("The till has to round up") && all.contains("till-50.txt"), "{model}");
        assert!(w.notes(thing).contains(&GOT), "{:?}", w.notes(thing));
    }
}

/// A model that cannot see one is not stopped by it: it has the path, and looks when it has to.
#[tokio::test]
async fn a_picture_that_was_given_before_is_told_by_its_path() {
    let (folder, _host, mut w) = desk().await;
    let thing = w.thread().await;
    let file = folder.path().join("receipt.png");
    fs::write(&file, "no picture").unwrap();
    let item = ItemId::new();
    w.ok(Act::Say {
        thing,
        item,
        text: "say I see it".into(),
        files: vec![file.to_string_lossy().into()],
        pick: Some(pick("fine")),
        how: How::Next,
        chosen: vec![],
        by_hand: vec![],
    })
    .await;
    w.ended(thing, 1).await;
    say_as(&mut w, thing, "say I go on", made("fine")).await;
    w.ended(thing, 2).await;
    let about = heard(folder.path()).0;
    assert!(about.contains(&format!("Attached: {}", file.display())), "{about}");
    assert_eq!(
        told(folder.path()).iter().filter(|it| it.starts_with("given ")).count(),
        1,
        "the file itself went once"
    );
    assert_eq!(w.notes(thing), [GOT], "one line, once");
}

/// What the program of the last agent made of the talk is the best there is of its middle. Only the
/// line of its memory has it too.
#[tokio::test]
async fn what_the_last_agent_noted_goes_on_to_the_next_one() {
    let (folder, _host, mut w) = desk().await;
    let thing = long(&mut w).await;
    w.say(thing, "full 62\nshorten The boss wants it to round to five\nsay Shorter").await;
    w.ended(thing, 62).await;
    for n in 0..20 {
        w.say(thing, &format!("say More {n} {}", "word ".repeat(800))).await;
        w.ended(thing, 63 + n).await;
    }
    say_as(&mut w, thing, "say I go on", made("fine")).await;
    w.ended(thing, 83).await;
    let (about, missed) = heard(folder.path());
    assert!(about.len() < 32_000);
    let about = about + &missed;
    let (first, noted) = (about.find("The till has to round up"), about.find("The boss wants it to round to five"));
    assert!(first.is_some() && noted > first, "{first:?} {noted:?}");
    let seen = w.all(thing).any(|it| match &it.body {
        // The line of its memory has it for who opens that.
        Body::Said(_) | Body::Compacted(_) => false,
        body => format!("{body:?}").contains("round to five"),
    });
    assert!(!seen, "it stands nowhere else");
}

/// Its program lost its session, or something that it heard was taken back: then it is told of all that was said, not only of
/// what came after its last turn. So much goes with the message, and it stays whole when Nova ends before that one goes.
#[tokio::test]
async fn one_that_lost_a_long_session_is_told_of_all_of_it() {
    for how in ["lost", "taken back"] {
        let (folder, mut host, mut w) = desk().await;
        fs::write(folder.path().join("go"), "").unwrap();
        let other = w.thread_with(pick("fine")).await;
        w.look_at(other).await;
        w.say(other, "full 1 1000000\nsay Known").await;
        w.ended(other, 1).await;
        let thing = long(&mut w).await;
        let id = remember(&mut w).await;
        w.say(thing, "say I know").await;
        w.ended(thing, 62).await;
        host.kill();
        // It came with a message, so it stays in what its program knows.
        had_heard(folder.path(), "told_since", thing, id);
        if how == "lost" {
            fs::write(folder.path().join("refuses"), "Pretend no longer has this session. Start a new one.").unwrap();
        }
        host.start_again();
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        if how != "lost" {
            w.ok(Act::Forget { id, at: None }).await;
        }
        w.say(thing, "say I go on").await;
        w.until("the answer", |w| w.words(thing).last() == Some(&"I go on") && !w.busy(thing)).await;
        let (about, missed) = heard(folder.path());
        let all = about + &missed;
        assert!(all.contains("The till has to round up") && all.contains("Answer 59"), "{how}: {}", all.len());
        let anew = "The agent's session was missing, so Nova sent it a summary.";
        assert_eq!(w.notes(thing).contains(&anew), how == "lost", "{how}: {:?}", w.notes(thing));
    }
}

/// What it noted can hold a sentence that the person took back.
#[tokio::test]
async fn what_an_agent_noted_goes_with_a_sentence_that_it_heard_there() {
    let (folder, _host, mut w) = desk().await;
    let id = remember(&mut w).await;
    let thing = long(&mut w).await;
    // It came with a message: what it is asked after the first time is made of the summary that has it.
    had_heard(folder.path(), "told_since", thing, id);
    let noted = || {
        let mut store = nova_store::Store::open(&folder.path().join("nova.db")).unwrap();
        let it = store.write(nova_store::Keep::Soon, |w| w.kept::<serde_json::Value>("summary", thing.0)).unwrap().0;
        it.map(|it| it["text"].as_str().unwrap().to_owned()).unwrap_or_default()
    };
    for (n, says) in ["The boss wants it to round to five", "It rounds to five"].into_iter().enumerate() {
        w.say(thing, &format!("full 62\nshorten {says}\nsay Shorter")).await;
        w.ended(thing, 62 + n).await;
        assert_eq!(noted(), says);
    }
    w.ok(Act::Forget { id, at: None }).await;
    assert_eq!(noted(), "", "no word of it stays");
    // Its program may know it still, and say it again.
    w.say(thing, "full 62\nshorten It still rounds to five\nsay Shorter").await;
    w.ended(thing, 64).await;
    for n in 0..20 {
        w.say(thing, &format!("say More {n} {}", "word ".repeat(800))).await;
        w.ended(thing, 65 + n).await;
    }
    say_as(&mut w, thing, "say I go on", made("fine")).await;
    w.ended(thing, 85).await;
    let (about, missed) = heard(folder.path());
    assert!(!(about + &missed).contains("what the last agent noted"));
}
