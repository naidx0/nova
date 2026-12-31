//! A disk without room. `sh crates/nova-host/tests/small-disk.sh` makes one of 4 MB on Linux and runs this on it.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use std::{fs, io::Write, path::Path};

/// A folder on the small disk.
pub fn small() -> tempfile::TempDir {
    tempfile::tempdir_in(std::env::var_os("NOVA_SMALL_DISK").expect("a small disk")).unwrap()
}

/// Takes every byte that is left.
pub fn fill(file: &Path) {
    let mut all = fs::File::create(file).unwrap();
    for size in [4096, 1] {
        while all.write_all(&vec![0; size]).is_ok() {}
    }
}

#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn a_full_disk_refuses_in_plain_words_and_loses_nothing() {
    let disk = std::path::PathBuf::from(std::env::var("NOVA_SMALL_DISK").expect("a small disk"));
    let (folder, all) = (disk.join("data"), disk.join("all"));
    fs::create_dir_all(&folder).unwrap();
    let _host = Engine::start(&folder);
    let mut w = Window::open(&folder);
    let thing = w.thread().await;
    w.say(thing, "say before").await;
    w.ended(thing, 1).await;

    fill(&all);
    let (item, act) = say(thing, &format!("say after\n{}", "think again and again\n".repeat(8_000)));
    let id = ActId::new();
    let Outcome::No(no) = w.act_as(id, act.clone()).await else { panic!("kept without room") };
    assert_eq!(no.words, "The disk is full, so Nova could not save. Make some room and try again.");
    assert!(w.sent(item).is_none() && !w.busy(thing));
    // Reading still works.
    w.send(Up::Get { id: 1, get: Get::Find { text: "before".into(), count: 9 } });
    w.until("found", |w| w.got.len() == 1).await;
    assert!(matches!(&w.got[0], Got::Find(found) if found.len() == 1));

    // With room again the very same act goes through, once.
    fs::remove_file(&all).unwrap();
    assert_eq!(w.act_as(id, act).await, Outcome::Ok);
    w.ended(thing, 2).await;
    assert_eq!((w.words(thing), times_told(&folder, "say after")), (vec!["before", "after"], 1));

    // In the middle of a turn: it cannot be written down, so it does not go on, and says so once it can.
    w.say(thing, "say half\nsleep 500\nflood 900\nsay unseen\nwait").await;
    w.until("the first half", |w| w.words(thing).last() == Some(&"half")).await;
    fill(&all);
    w.wait(2_500).await;
    fs::remove_file(&all).unwrap();
    w.ended(thing, 3).await;
    assert!(
        matches!(&w.ends(thing)[2], Why::Failed(words) if words.contains("The disk is full")),
        "{:?}",
        w.ends(thing)
    );
    w.assert_closed(thing);
    w.say(thing, "say good again").await;
    w.ended(thing, 4).await;
    assert_eq!(w.words(thing).last(), Some(&"good again"));
}

<<<<<<< the-base
/// Nova breaks in a turn while the disk is full. The session says so as soon as there is room, at the latest.
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn a_session_that_breaks_on_a_full_disk_says_so_once_there_is_room() {
    let disk = std::path::PathBuf::from(std::env::var_os("NOVA_SMALL_DISK").unwrap());
    let (data, all) = (small(), disk.join("all-broke"));
    let _host = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thing = w.thread().await;
    w.say(thing, "say half\nsleep 500\nsay unseen\nwait").await;
    w.until("the first half", |w| w.words(thing).last() == Some(&"half")).await;
    fs::write(data.path().join("breaks-turns"), "1").unwrap();
    fill(&all);
    // The log of the store can still have room of its own for these few words. Then it says so at once. That it says so later
    // when it has none is in `loops.rs`.
    w.wait(2_500).await;
    fs::remove_file(&all).unwrap();
    // Also when somebody writes before Nova has said so.
    w.say(thing, "say on").await;
    let broke = Why::Failed("Nova broke here. Send again.".into());
    w.until("it says so", |w| w.ends(thing).first() == Some(&broke) && !w.busy(thing)).await;
    w.say(thing, "say good again").await;
    w.until("it goes on", |w| w.words(thing).last() == Some(&"good again") && !w.busy(thing)).await;
}

||||||| d0ad81d337
=======
/// Nova breaks in a turn while nothing can be kept. The session says so as soon as there is room.
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn a_session_that_breaks_on_a_full_disk_says_so_once_there_is_room() {
    let disk = std::path::PathBuf::from(std::env::var_os("NOVA_SMALL_DISK").unwrap());
    let (data, all) = (small(), disk.join("all-broke"));
    let _host = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thing = w.thread().await;
    w.say(thing, "say half\nsleep 500\nsay unseen\nwait").await;
    w.until("the first half", |w| w.words(thing).last() == Some(&"half")).await;
    fs::write(data.path().join("breaks-turns"), "1").unwrap();
    fill(&all);
    w.wait(2_500).await;
    assert!(w.ends(thing).is_empty());
    fs::remove_file(&all).unwrap();
    // Also when somebody writes before Nova has said so.
    w.say(thing, "say on").await;
    let broke = Why::Failed("Nova broke here. Send again.".into());
    w.until("it says so", |w| w.ends(thing).first() == Some(&broke) && !w.busy(thing)).await;
    w.say(thing, "say good again").await;
    w.until("it goes on", |w| w.words(thing).last() == Some(&"good again") && !w.busy(thing)).await;
}

>>>>>>> as-it-was
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn a_full_disk_and_a_lost_window_keep_the_same_message_id() {
    let disk = std::path::PathBuf::from(std::env::var_os("NOVA_SMALL_DISK").unwrap());
    let data = tempfile::tempdir_in(&disk).unwrap();
    let dir = data.path();
    let mut host = Engine::start(dir);
    let mut w = Window::open(dir);
    let t = w.thread().await;
    w.say(t, "say earlier").await;
    w.ended(t, 1).await;
    let pad = disk.join("padding");
    let mut f = fs::File::create_new(&pad).unwrap();
    // Bound the write even if the test volume was not mounted.
    for _ in 0..8192 {
        if let Err(e) = f.write_all(&[1; 4096]) {
            assert_eq!(e.kind(), std::io::ErrorKind::StorageFull);
            break;
        }
    }
    assert!(f.metadata().unwrap().len() < 32 << 20, "expected a small test volume");
    drop(f);
    let id = ActId::new();
    let (item, act) = say(t, &format!("say restored\n{}", "think again and again\n".repeat(8000)));
    let Outcome::No(no) = w.act_as(id, act.clone()).await else { panic!("saved on a full disk") };
    assert_eq!(no.words, "The disk is full, so Nova could not save. Make some room and try again.");
    assert!(w.sent(item).is_none());
    drop(w);
    host.kill();
    fs::remove_file(pad).unwrap();
    host.start_again();
    let mut next = Window::open(dir);
    next.look_at(t).await;
    assert_eq!(next.words(t), ["earlier"]);
    assert!(next.sent(item).is_none());
    assert_eq!(next.act_as(id, act.clone()).await, Outcome::Ok);
    assert_eq!(next.act_as(id, act).await, Outcome::Ok);
    next.ended(t, 2).await;
    assert_eq!(next.words(t), ["earlier", "restored"]);
    assert_eq!(next.all(t).filter(|i| i.id == item).count(), 1);
    assert_eq!(times_told(dir, "say restored"), 1);
    next.assert_closed(t);
}

/// Room runs out while an agent works. Both messages were taken before that: what the person was told to be kept is there
/// afterwards, nothing goes to an agent twice, and until there is room again Nova says what is wrong.
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn a_disk_that_fills_up_after_a_message_was_taken_loses_and_repeats_nothing() {
    let disk = std::path::PathBuf::from(std::env::var_os("NOVA_SMALL_DISK").unwrap());
    let full = "The disk is full, so Nova could not save. Make some room and try again.";
    let says = |w: &Window, t| w.things.get(&t).is_some_and(|it| it.line.contains("The disk is full"));
    for kills in [false, true] {
        let data = tempfile::tempdir_in(&disk).unwrap();
        let (dir, pad) = (data.path(), data.path().join("padding"));
        let mut host = Engine::start(dir);
        let mut w = Window::open(dir);
        let t = w.thread().await;
        let first = w.say(t, "say half\nsleep 700\nflood 900\nsay unseen\nwait").await;
        w.until("the first half", |w| w.words(t).last() == Some(&"half")).await;
        let second = w.say(t, "say second").await;
        assert_eq!(w.sent(second), Some(Sent::Waiting));
        fill(&pad);
        w.until("it says what is wrong while it is so", |w| says(w, t)).await;
        assert_eq!(times_told(dir, "say second"), 0, "nothing goes on that cannot be written down");
        let (_, act) = say(t, &format!("say third\n{}", "think again and again\n".repeat(8_000)));
        assert!(matches!(w.act(act).await, Outcome::No(no) if no.words == full));
        if kills {
            drop(w);
            host.kill();
            fs::remove_file(&pad).unwrap();
            host.start_again();
            w = Window::open(dir);
            w.look_at(t).await;
            w.until("its row", |w| w.things.contains_key(&t)).await;
        } else {
            fs::remove_file(&pad).unwrap();
        }
        w.ended(t, 1).await;
        // What waited behind a turn that went wrong is not sent by itself. It stays, and says that nobody got it.
        assert_eq!((w.words(t), w.sent(first), w.sent(second)), (vec!["half"], Some(Sent::Taken), Some(Sent::NotSent)));
        w.say(t, "say good again").await;
        w.ended(t, 2).await;
        assert_eq!(w.words(t), ["half", "good again"]);
        assert!([first, second].iter().all(|it| w.all(t).filter(|i| i.id == *it).count() == 1));
        assert_eq!(["say half", "say second", "say good"].map(|it| times_told(dir, it)), [1, 0, 1]);
        w.assert_closed(t);
        assert!(!says(&w, t), "and no longer when there is room");
    }
}

/// The disk is full when helpers are done, and has room again later, with no start in between. Their session hears of each
/// once, and nobody waits for ever.
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn what_helpers_bring_while_the_disk_is_full_comes_when_there_is_room() {
    let disk = std::path::PathBuf::from(std::env::var_os("NOVA_SMALL_DISK").unwrap());
    for full_after in [100, 500, 700, 750, 800, 900, 1_100, 1_500, 2_500] {
        let data = tempfile::tempdir_in(&disk).unwrap();
        let (dir, pad) = (data.path(), data.path().join("padding"));
        let _host = Engine::start(dir);
        let mut w = Window::open(dir);
        let boss = w.thread().await;
        let start = |name: &str, does: &str| format!("tool start {}", serde_json::json!({"name": name, "words": does}));
        w.say(
            boss,
            &[start("One", "sleep 700\nsay one is ready"), start("Two", "sleep 900\nsay two is ready")].join("\n"),
        )
        .await;
        w.until("both helpers", |w| {
            ["One", "Two"].iter().all(|name| w.things.values().any(|it| it.name == *name)) && w.ends(boss).len() == 1
        })
        .await;
        w.wait(full_after).await;
        fill(&pad);
        let (_, act) = say(boss, &format!("say no\n{}", "think again and again\n".repeat(8_000)));
        assert!(matches!(w.act(act).await, Outcome::No(_)), "it is full");
        w.wait(3_500).await;
        fs::remove_file(&pad).unwrap();
        // However it went with them, their session is told about both of them, and all come to rest.
        let heard = |w: &Window, name: &str| {
            let said = w.all(boss).filter_map(|it| if let Body::Said(said) = &it.body { Some(said) } else { None });
            said.filter(|it| it.by != Who::Me).map(|it| it.text.matches(&format!("\"{name}\"")).count()).sum::<usize>()
        };
        w.until(&format!("both are told, full after {full_after} ms"), |w| {
            heard(w, "One") > 0 && heard(w, "Two") > 0 && !w.things.values().any(Thing::busy)
        })
        .await;
        w.wait(300).await;
        assert_eq!((heard(&w, "One"), heard(&w, "Two")), (1, 1), "full after {full_after} ms");
    }
}

/// One of three helpers ends while the disk is full, and the third stood in line for its place, with more words behind its
/// order. It begins when there is room, with no start in between, and hears all of it once.
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn a_helper_in_line_begins_when_the_disk_has_room_again() {
    use desk::puppet::*;
    use nova_agents::{Event, Tell};
    use nova_model::tools::{Use, Want};
    let disk = std::path::PathBuf::from(std::env::var_os("NOVA_SMALL_DISK").unwrap());
    let data = tempfile::tempdir_in(&disk).unwrap();
    let (dir, pad) = (data.path(), data.path().join("padding"));
    let (a, mut programs) = Puppet::new("a", std::time::Duration::ZERO);
    let limits = nova_host::Limits { helpers: |_, _| Some(0), ..nova_host::Limits::default() };
    let _host = Here::by(dir, &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(dir);
    let boss = w.thread_with(pick_of("a")).await;
    w.say(boss, "Many things to do").await;
    let mut p = programs.next().await;
    let _key = p.begin().await;
    for n in 0..3 {
        let given =
            serde_json::json!({"start": {"words": format!("Do part {n}."), "name": format!("part {n}"), "agent": "a"}});
        let want: Want = serde_json::from_value(given).unwrap();
        w.send(Up::Get { id: n, get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want }) });
        w.until("it is ordered", |w| w.got.len() > n as usize).await;
    }
    let (mut one, _two) = (programs.next().await, programs.next().await);
    let key = one.begin().await;
    w.until("the third waits", |w| w.things.values().filter(|it| it.waits).count() == 1).await;
    let third = w.things.values().find(|it| it.waits).unwrap().id;
    let given = serde_json::json!({"say": {"to": tools::short(third.0), "words": "And the phone, too."}});
    let want: Want = serde_json::from_value(given).unwrap();
    w.send(Up::Get { id: 3, get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want }) });
    w.until("it is told more", |w| w.got.len() > 3).await;
    fill(&pad);
    let (_, act) = say(boss, &format!("say no\n{}", "think again and again\n".repeat(8_000)));
    assert!(matches!(w.act(act).await, Outcome::No(_)), "it is full");
    one.end(key, Why::Done).await;
    w.wait(300).await;
    drop(one);
    w.wait(3_000).await;
    fs::remove_file(&pad).unwrap();
    let (mut heard, mut p) = (vec![], programs.next().await);
    while !w.things.get(&third).is_some_and(|it| !it.busy()) {
        if let Ok(Some(Tell::Say { key, text, .. } | Tell::Steer { key, text, .. })) =
            tokio::time::timeout(std::time::Duration::from_millis(300), p.told.recv()).await
        {
            p.tell(Event::Began(Some(key.clone()))).await;
            p.end(key, Why::Done).await;
            heard.push(text);
        }
        w.wait(50).await;
    }
    let count = |what: &str| heard.iter().map(|it| it.matches(what).count()).sum::<usize>();
    assert_eq!((count("Do part 2."), count("And the phone, too.")), (1, 1), "{heard:?}");
}
