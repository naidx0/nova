//! What is big, odd or slow costs itself and nothing else.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_host::{Limits, Options, Within};
use nova_model::*;
use serde_json::json;
use std::time::Duration;
use tokio::{sync::oneshot, time::sleep};

/// More than a window may be behind, while another thread's agent never stops talking.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_thread_opens_while_another_one_works() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let long = w.make(Kind::Room).await;
    for _ in 0..60 {
        w.say(long, &"words ".repeat(43_000)).await;
    }
    let busy = w.thread_with(pick_of("a")).await;
    w.say(busy, "go").await;
    let mut p = programs.next().await;
    p.begin().await;
    let talk = tokio::spawn(async move {
        loop {
            p.words("p", "word ").await;
            sleep(Duration::from_millis(5)).await;
        }
    });
    let mut new = Window::open(folder.path());
    new.send(Up::Open { thing: long, since: None, last: 100 });
    new.until("all of it", |w| w.all(long).count() == 60).await;
    assert_eq!(new.byes, 0, "it was thrown out");
    talk.abort();
}

/// From before there was a limit for addresses: together more than one frame can hold.
#[tokio::test]
async fn the_list_opens_however_big_its_rows_are() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let page = |url: String| Kind::Page { url, profile: Profile::Agents };
    let workspace = w.workspace().await;
    let too_long = Act::Make { id: ThingId::new(), workspace, kind: page("x".repeat(2 << 20)), name: None };
    assert_eq!(w.no(too_long).await, NoCode::Invalid);
    for _ in 0..9 {
        w.make(page("https://example.com".into())).await;
    }
    host.kill();
    let db = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
    let long = format!("data:,{}", "x".repeat(2 << 20));
    db.execute("UPDATE rows SET json = replace(json, 'https://example.com', ?)", [long]).unwrap();
    drop(db);
    host.kill_and_start();
    Window::open(folder.path()).until("every page", |w| w.things.len() == 10).await;
}

#[tokio::test]
async fn many_long_messages_that_are_not_sent_say_so_in_every_window() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    for _ in 0..17 {
        w.say(thing, "a log").await;
    }
    // A window that calls before the engine listens hears that, too.
    let before = w.byes;
    // Made long where they lie: sending them costs a test without optimization most of a minute. All of them together are
    // more than one frame can hold.
    let db = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
    let long = db.execute(
        "UPDATE items SET json = replace(json, 'a log', ?1) WHERE instr(json, 'a log')",
        ["log".repeat(340_000)],
    );
    assert_eq!(long.unwrap(), 17);
    p.end(key, Why::Failed("No.".into())).await;
    let not_sent = |w: &Window| w.all(thing).filter(|i| w.sent_of(i) == Some(Sent::NotSent)).count();
    w.until("not sent", |w| not_sent(w) == 17 && w.ends(thing).len() == 1).await;
    assert_eq!(w.byes - before, 1, "it had to start again");
    let mut new = Window::open(folder.path());
    new.look_at(thing).await;
    new.until("the same", |new| not_sent(new) == 17 && new.ends(thing).len() == 1).await;
}

#[tokio::test]
async fn a_thread_with_many_files_opens() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let room = w.make(Kind::Room).await;
    let file = folder.path().join("a".repeat(100));
    std::fs::write(&file, "x").unwrap();
    let file = file.display().to_string();
    let with = |count: usize| Act::Say {
        thing: room,
        item: ItemId::new(),
        text: "look".into(),
        files: vec![file.clone(); count],
        pick: None,
        how: How::Next,
        chosen: vec![],
        by_hand: vec![],
    };
    let most = (1 << 20) / file.len();
    assert_eq!(w.no(with(most)).await, NoCode::Invalid, "a message has no limit");
    for _ in 0..19 {
        w.ok(with(most * 4 / 5)).await;
    }
    w.look_at(room).await;
    w.until("every message", |w| w.all(room).count() == 19).await;
}

/// Changes words in the file, as a later version could have written them.
fn change(folder: &std::path::Path, table: &str, from: &str, to: &str) {
    let db = rusqlite::Connection::open(folder.join("nova.db")).unwrap();
    let changed =
        db.execute(&format!("UPDATE {table} SET json = replace(json, ?1, ?2) WHERE instr(json, ?1)"), [from, to]);
    assert_eq!(changed.unwrap(), 1);
}

#[tokio::test]
async fn what_a_later_version_made_costs_only_itself_and_stays_as_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let (room, board, lost) =
        (w.make(Kind::Room).await, w.make(Kind::Terminal { shell: None }).await, w.make(Kind::Room).await);
    w.ok(Act::Rename { id: lost, name: "to be a routine".into() }).await;
    w.say(room, "one").await;
    w.say(room, "two").await;
    w.say(room, "three").await;
    host.kill();
    change(folder.path(), "rows", r#"{"terminal":{"shell":null}}"#, r#"{"sheet":{"rows":3}}"#);
    let new = folder.path().join("nova.db");
    let db = rusqlite::Connection::open(new).unwrap();
    db.execute(r#"UPDATE rows SET json = '{"routine' || substr(json, 8) WHERE json LIKE '%to be a routine%'"#, [])
        .unwrap();
    drop(db);
    change(
        folder.path(),
        "items",
        r#""text":"two","files":[],"pick":null,"sent":"taken""#,
        r#""text":"two","sent":"read""#,
    );
    host.kill_and_start();
    let mut w = Window::open(folder.path());
    w.until("the list", |w| w.things.len() == 3 && w.odd.len() == 1).await;
    w.look_at(room).await;
    let odd: Vec<_> = w.all(room).map(|i| matches!(i.body, Body::Unknown(_))).collect();
    assert_eq!(odd, [false, true, false]);
    // It can be renamed without losing what it is.
    w.ok(Act::Rename { id: board, name: "Numbers".into() }).await;
    let sheet = |w: &Window| matches!(&w.thing(board).kind, Kind::Unknown(k) if k["sheet"]["rows"] == 3);
    w.until("the new name", |w| w.thing(board).name == "Numbers").await;
    assert!(sheet(&w));
    let Outcome::No(no) = w.act(Act::Rename { id: lost, name: "x".into() }).await else { panic!("it was renamed") };
    assert!(no.words.contains("newer Nova"), "{no:?}");
}

/// The message that waits cannot be understood, or not even be read.
#[tokio::test]
async fn a_message_that_cannot_be_read_does_not_make_a_thread_work_for_ever() {
    for (to, mark, line) in [(r#""scheduled""#, Mark::Idle, ""), ("broken", Mark::Stopped, "damaged")] {
        let folder = tempfile::tempdir().unwrap();
        let mut host = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        // This one never starts, so the message still waits.
        let thing = w.thread_with(pick("slow")).await;
        w.say(thing, "hello").await;
        host.kill();
        change(folder.path(), "items", r#""sent":"waiting""#, &format!(r#""sent":{to}"#));
        host.kill_and_start();
        let mut w = Window::open(folder.path());
        w.until("an end", |w| w.things.contains_key(&thing) && !w.busy(thing)).await;
        assert!(w.thing(thing).mark == mark && w.thing(thing).line.contains(line), "{:?}", w.thing(thing));
    }
}

/// It asks for the same big message again and again, and takes none of it.
#[tokio::test]
async fn a_window_that_asks_and_does_not_read_gets_only_so_much() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let room = w.make(Kind::Room).await;
    w.say(room, &"words ".repeat(170_000)).await;
    let mut raw = Raw::open(folder.path()).await;
    for _ in 0..30 {
        raw.say(&Up::Open { thing: room, since: None, last: 1 });
    }
    // What has an answer was made for it. The host must not have made them all.
    let act = Do { id: ActId::new(), act: Act::Rename { id: room, name: "asked for everything".into() } };
    raw.say(&Up::Do(act));
    w.wait(3_000).await;
    assert_ne!(w.thing(room).name, "asked for everything", "30 MB of answers lie there for nobody");
    // As soon as it reads, it gets them all.
    let mut answers = 0;
    while !matches!(raw.hear().await, Down::Done { .. }) {
        answers += 1;
    }
    assert_eq!(answers, 30);
}

/// A message names a file, and the disk takes its time to say whether it is there: until the test lets it.
#[tokio::test(flavor = "multi_thread")]
async fn looking_for_files_holds_nobody_up() {
    let folder = tempfile::tempdir().unwrap();
    // Whoever asks the disk does it on a thread for that. This engine has one, and here it is taken meanwhile.
    let mut threads = tokio::runtime::Builder::new_multi_thread();
    let threads = threads.worker_threads(2).max_blocking_threads(1).enable_all().build().unwrap();
    let engine = threads.handle().clone();
    let options = Options {
        folder: folder.path().into(),
        name: "Here".into(),
        agents: vec![],
        limits: Limits::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::on(threads, options, None);
    let (mut w, mut other) = (Window::open(folder.path()), Window::open(folder.path()));
    let (room, mine) = (w.make(Kind::Room).await, other.make(Kind::Room).await);
    let file = folder.path().join("a");
    std::fs::write(&file, "x").unwrap();
    let ((taken, is_taken), (let_go, waits)) = (oneshot::channel(), oneshot::channel::<()>());
    engine.spawn_blocking(move || (taken.send(()), waits.blocking_recv()));
    is_taken.await.unwrap();
    let before = w.done.len();
    let (item, files) = (ItemId::new(), vec![file.display().to_string()]);
    let act = Act::Say {
        thing: room,
        item,
        text: "look".into(),
        files,
        pick: None,
        how: How::Next,
        chosen: vec![],
        by_hand: vec![],
    };
    w.send(Up::Do(Do { id: ActId::new(), act }));
    for n in 0..20 {
        other.ok(Act::Rename { id: mine, name: format!("Name {n}") }).await;
    }
    w.wait(200).await;
    assert_eq!(w.done.len(), before, "it is said before the disk was asked");
    let_go.send(()).unwrap();
    w.until("the answer of the disk", |w| w.done.len() > before).await;
    assert_eq!(w.done[before].1, Outcome::Ok);
}

#[tokio::test]
async fn what_a_newer_window_asks_for_is_answered() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut raw = Raw::open(folder.path()).await;
    let id = ActId::new();
    raw.say(&json!({ "dance": { "how": "well" } }));
    raw.say(&json!({ "do": { "id": id, "act": { "archive": { "id": ThingId::new() } } } }));
    raw.say(&json!({ "get": { "id": 7, "get": { "weather": {} } } }));
    let Down::Done { id: answered, outcome: Outcome::No(no) } = raw.hear().await else { panic!("no answer") };
    assert!(answered == id && no.words.contains("Update Nova on that computer"), "{no:?}");
    let Down::Got { id: 7, got: Err(no) } = raw.hear().await else { panic!("no answer") };
    assert!(no.words.contains("Update Nova on that computer"), "{no:?}");
}

/// The newest item streams, and the window asks for it as an older page again and again.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_page_never_takes_words_back() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go").await;
    let mut p = programs.next().await;
    p.begin().await;
    p.words("p", "start").await;
    w.until("words", |w| !w.words(thing).is_empty()).await;
    let talk = tokio::spawn(async move {
        loop {
            p.words("p", "0123456789").await;
            sleep(Duration::from_micros(200)).await;
        }
    });
    let raw = &mut Raw::open(folder.path()).await;
    raw.say(&Up::Open { thing, since: None, last: 9 });
    let (mut back, mut length) = (0, 0);
    let ask =
        |raw: &Raw, id| raw.say(&Up::Get { id, get: Get::Older { thing, before: 1 << 30, count: 1, light: false } });
    for id in 0..20 {
        ask(raw, id);
    }
    let mut answers = 0;
    while answers < 1_000 {
        match raw.hear().await {
            Down::Items { items, .. } => {
                if let Some(Item { body: Body::Words { text, .. }, .. }) = items.last() {
                    length = text.len();
                }
            }
            Down::Grow { at, text, .. } => length = at as usize + text.len(),
            Down::Got { got: Ok(Got::Older { items, .. }), id } => {
                let Body::Words { text, .. } = &items[0].body else { panic!("{items:?}") };
                back += usize::from(text.len() < length);
                answers += 1;
                ask(raw, id);
            }
            _ => {}
        }
    }
    talk.abort();
    assert_eq!(back, 0, "of {answers} older pages so many had fewer words than the window had before");
}
