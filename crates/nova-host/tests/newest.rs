//! A computer brings itself to the newest Nova because its person said so at another one of theirs. What fetches and starts
//! it is a pretend one here: it says what the test wrote.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_link::{Accepted, Ear, Line, Local, Out, Road};
use nova_model::*;
use std::{fs, io::Write, path::Path, time::Duration};
use tokio::time::timeout;

struct Asks {
    ear: Ear,
    line: Line,
}

impl Asks {
    async fn of(folder: &Path, begins: bool) -> Self {
        let (ear, line) = dial(folder).await;
        let it = Self { ear, line };
        it.say(begins, false);
        it
    }

    fn say(&self, begins: bool, now: bool) {
        self.line.send(Out::words(&Newest { begins, now }).unwrap());
    }

    async fn hears(&mut self) -> HowNew {
        let it: HowFar = timeout(LONG_ENOUGH, self.ear.next()).await.expect("no answer").expect("the engine is gone");
        assert_eq!(it.host.version, env!("CARGO_PKG_VERSION"));
        it.far
    }

    async fn until(&mut self, what: impl Fn(&HowNew) -> bool) -> HowNew {
        loop {
            let far = self.hears().await;
            if what(&far) {
                return far;
            }
        }
    }
}

/// An engine that has just started has no door yet.
async fn dial(folder: &Path) -> (Ear, Line) {
    let stream = timeout(LONG_ENOUGH, async {
        loop {
            if let Ok(stream) = Local::of(folder).unwrap().dial().await {
                return stream;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let (ear, line, send) = nova_link::open(stream.await.expect("no engine"));
    tokio::spawn(send);
    (ear, line)
}

fn says(folder: &Path, line: &str) {
    let mut to = fs::OpenOptions::new().create(true).append(true).open(folder.join("newest")).unwrap();
    writeln!(to, "{line}").unwrap();
}

fn starts(folder: &Path) -> String {
    fs::read_to_string(folder.join("newest-asked")).unwrap_or_default()
}

#[tokio::test]
async fn a_press_brings_it_once_and_everybody_who_asks_sees_how_far_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut one = Asks::of(at, true).await;
    one.until(|it| *it == HowNew::Looks).await;
    says(at, r#"{"is":"getting","version":"0.9.0","percent":40}"#);
    let far = HowNew::Getting { version: "0.9.0".into(), percent: 40 };
    one.until(|it| *it == far).await;
    // The line broke, and it is said again.
    drop(one);
    let mut again = Asks::of(at, true).await;
    assert_eq!(again.hears().await, far);
    let mut looks = Asks::of(at, false).await;
    assert_eq!(looks.hears().await, far);
    assert_eq!(starts(at), "true\n", "one is enough");
    says(at, r#"{"is":"newest"}"#);
    says(at, "end");
    for it in [&mut again, &mut looks] {
        it.until(|it| *it == HowNew::Newest).await;
    }
}

#[tokio::test]
async fn a_press_while_it_only_looks_how_far_it_is_is_not_lost() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut looks = Asks::of(at, false).await;
    // Else whoever follows it from elsewhere takes it for one that is away.
    assert_eq!(looks.hears().await, HowNew::Looks, "it answers before its program has said a word");
    while starts(at) != "false\n" {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let mut press = Asks::of(at, true).await;
    says(at, r#"{"is":"rests"}"#);
    says(at, "end");
    assert_eq!(press.hears().await, HowNew::Looks);
    while starts(at) != "false\ntrue\n" {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn work_is_named_and_waited_for_until_the_person_says_finish_now() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread().await;
    w.say(thing, "wait").await;
    w.until("it works", |w| matches!(w.thing(thing).mark, Mark::Working { .. })).await;
    let mut press = Asks::of(at, true).await;
    says(at, r#"{"is":"waits","version":"0.9.0"}"#);
    let far = press.until(|it| matches!(it, HowNew::Waits { .. })).await;
    let name = w.thing(thing).name.clone();
    assert_eq!(far, HowNew::Waits { version: "0.9.0".into(), sessions: vec![name], terminals: 0 });
    // The new version asks for room, as it does on every computer.
    let (mut ear, line) = dial(at).await;
    let program = std::env::current_exe().unwrap().display().to_string();
    line.send(Out::words(&MakeRoom { program, now: false, idle: false }).unwrap());
    let mut room = async || timeout(LONG_ENOUGH, ear.next::<Stays>()).await.unwrap().unwrap();
    assert!(matches!(room().await, Stays::Until { threads: 1, .. }));
    press.say(false, true);
    while room().await != Stays::Leaves {}
}

#[tokio::test]
async fn a_late_finish_now_is_not_kept_for_the_next_update() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut press = Asks::of(at, true).await;
    says(at, r#"{"is":"newest"}"#);
    says(at, "end");
    press.until(|it| *it == HowNew::Newest).await;
    press.say(false, true);
    let mut w = Window::open(at);
    let thing = w.thread().await;
    w.say(thing, "wait").await;
    w.until("it works", |w| matches!(w.thing(thing).mark, Mark::Working { .. })).await;
    let mut asks = crate::leave::Asks::of(at, &std::env::current_exe().unwrap()).await;
    let heard = asks.hears().await;
    assert!(matches!(heard, Stays::Until { threads: 1, .. }), "{heard:?}");
}

/// Its last word is said, and its program is still on its way out.
#[tokio::test]
async fn a_finish_now_after_the_last_word_cuts_nothing_off() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let thing = w.thread().await;
    w.say(thing, "wait").await;
    w.until("it works", |w| matches!(w.thing(thing).mark, Mark::Working { .. })).await;
    let mut press = Asks::of(at, true).await;
    says(at, r#"{"is":"newest"}"#);
    press.until(|it| *it == HowNew::Newest).await;
    press.say(false, true);
    // It is read in the order it was said, so this answer comes after it.
    press.say(true, false);
    press.until(|it| *it == HowNew::Looks).await;
    let mut asks = crate::leave::Asks::of(at, &std::env::current_exe().unwrap()).await;
    let heard = asks.hears().await;
    assert!(matches!(heard, Stays::Until { threads: 1, .. }), "{heard:?}");
}

#[tokio::test]
async fn one_that_breaks_off_says_so_and_another_press_begins_anew() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut press = Asks::of(at, true).await;
    says(at, r#"{"is":"getting","version":"0.9.0","percent":40}"#);
    says(at, "end");
    press.until(|it| matches!(it, HowNew::Refused { .. })).await;
    fs::remove_file(at.join("newest")).unwrap();
    press.say(true, false);
    press.until(|it| *it == HowNew::Looks).await;
    while starts(at) != "true\ntrue\n" {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    says(at, r#"{"is":"no_room"}"#);
    press.until(|it| *it == HowNew::NoRoom).await;
    // Pressed again before the program of the last try has gone, and by somebody who heard nothing of it.
    assert_eq!(Asks::of(at, true).await.hears().await, HowNew::Looks);
    assert_eq!(press.hears().await, HowNew::Looks);
    says(at, "end");
    while starts(at) != "true\ntrue\ntrue\n" {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The other side of it: the wish outlives the line and the engine that heard it.
#[tokio::test]
async fn who_asked_follows_it_through_the_change_to_the_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let it = nova_link::follow(Local::of(at).unwrap());
    let mut stands = it.stands.clone();
    let mut until = async |what: &dyn Fn(&nova_link::Stands) -> bool| {
        timeout(LONG_ENOUGH, stands.wait_for(what)).await.expect("in time").unwrap().clone()
    };
    until(&|it| *it == nova_link::Stands::Away).await;
    let host = Engine::start(at);
    let is = |far: HowNew| move |it: &nova_link::Stands| matches!(it, nova_link::Stands::Says(it) if it.far == far);
    // The program that only looked has said how far it is, and ends. Both lines at once: it reads whole lines only.
    fs::write(at.join("newest"), "{\"is\":\"rests\"}\nend\n").unwrap();
    until(&is(HowNew::Rests)).await;
    fs::remove_file(at.join("newest")).unwrap();
    it.brings(false);
    until(&is(HowNew::Looks)).await;
    says(at, r#"{"is":"changes","version":"0.9.0"}"#);
    until(&is(HowNew::Changes { version: "0.9.0".into() })).await;
    drop(host);
    fs::remove_file(at.join("newest")).unwrap();
    let _host = Engine::start(at);
    until(&is(HowNew::Looks)).await;
    says(at, r#"{"is":"newest"}"#);
    until(&is(HowNew::Newest)).await;
    says(at, "end");
}

/// The window there changes over. It hears it from the engine, and one that never heard of this passes over it.
#[tokio::test]
async fn a_window_that_is_open_there_hears_that_it_shall_change() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let (mut ear, line) = dial(at).await;
    line.send(Out::words(&Up::Hello { protocol: PROTOCOL, window: "one".into() }).unwrap());
    let mut hears = async || timeout(LONG_ENOUGH, ear.next::<Down>()).await.unwrap().unwrap();
    while !matches!(hears().await, Down::Welcome { .. }) {}
    let mut press = Asks::of(at, true).await;
    let far = r#"{"is":"opens","version":"0.9.0"}"#;
    says(at, far);
    says(at, "end");
    while hears().await != Down::ComesNewest {}
    press.until(|it| matches!(it, HowNew::Opens { .. })).await;
}

#[tokio::test]
async fn two_that_no_longer_understand_each_other_still_get_to_the_same_version() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let (mut ear, line) = dial(at).await;
    line.send(Out::words(&Up::Hello { protocol: PROTOCOL + 1, window: "newer".into() }).unwrap());
    let heard = timeout(LONG_ENOUGH, ear.next::<Down>()).await.unwrap().unwrap();
    assert!(matches!(heard, Down::Bye { .. }));
    let mut press = Asks::of(at, true).await;
    press.until(|it| *it == HowNew::Looks).await;
}

/// Another computer of the person may, and one that was let into a single room may not even ask.
#[tokio::test]
async fn a_guest_of_a_room_is_not_heard() {
    let folder = tempfile::tempdir().unwrap();
    let (door, _host) = crate::house::start(folder.path());
    let line = async |thread, who| {
        let (near, far) = tokio::io::duplex(1 << 16);
        let one = Accepted { stream: Box::new(far), thread, who, active: Box::new(|| true) };
        assert!(door.send(one).await.is_ok());
        let (ear, line, send) = nova_link::open(Box::new(near));
        tokio::spawn(send);
        line.send(Out::words(&Newest { begins: true, now: false }).unwrap());
        (ear, line)
    };
    let (mut own, _line) = line(None, Some("mine".into())).await;
    let it: HowFar = timeout(LONG_ENOUGH, own.next()).await.unwrap().unwrap();
    assert_eq!(it.far, HowNew::Cannot, "this one has nothing to do it with, and says so");
    let (mut guest, _line) = line(Some(ThingId::new()), None).await;
    assert!(timeout(LONG_ENOUGH, guest.next::<HowFar>()).await.unwrap().is_err(), "the line ends without a word");
}
