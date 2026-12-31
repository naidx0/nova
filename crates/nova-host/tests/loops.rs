//! What the engine does by itself goes on after it broke. The routines have theirs in `routines.rs`.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::*, *};
use nova_agents::Event;
use nova_host::{Limits, load::Room};
use nova_model::{
    health::Part,
    tools::{Use, Want},
    *,
};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    time::Duration,
};
use tokio::time::sleep;

async fn until(what: &str, is: impl Fn() -> bool) {
    for _ in 0..1_000 {
        if is() {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("never: {what}");
}

fn breaks(folder: &Path, name: &str, times: u32) {
    fs::write(folder.join(format!("breaks-{name}")), times.to_string()).unwrap();
}

#[tokio::test]
async fn each_part_that_breaks_begins_again() {
    let folder = tempfile::tempdir().unwrap();
    let all = ["connections", "letters", "background-commands", "usage", "questions"];
    all.iter().for_each(|name| breaks(folder.path(), name, 1));
    let ms = Duration::from_millis;
    let limits = Limits { logs: ms(100), mail: ms(200), calm: |_| true, ..Limits::default() };
    let _host = Here::with(folder.path(), &[], limits);
    let mut w = Window::open(folder.path());
    w.until("its Nova", |w| w.nova.is_some()).await;
    for name in all {
        until(name, || folder.path().join(format!("again-{name}")).exists()).await;
    }
}

#[tokio::test]
async fn what_breaks_again_and_again_is_said_until_it_is_well() {
    let folder = tempfile::tempdir().unwrap();
    breaks(folder.path(), "background-commands", 3);
    let _host = Here::with(folder.path(), &[], Limits { well: Duration::from_secs(2), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let mut seen = vec![];
    for _ in 0..200 {
        let had = w.got.len();
        w.send(Up::Get { id: 7, get: Get::Check(Part::Here) });
        w.until("how it is", |w| w.got.len() > had).await;
        let Some(Got::Checked(it)) = w.got.last() else { panic!() };
        if seen.last() != Some(&it.breaks) {
            seen.push(it.breaks.clone());
        }
        if seen.len() == 3 {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    // Once is an accident, and nobody has to read of it.
    assert_eq!(seen, [vec![], vec!["background commands".to_owned()], vec![]]);
}

<<<<<<< the-base
/// `p` starts a helper of its own.
async fn starts(w: &mut Window, p: &Program, name: &str) {
    let want = Want::Start {
        words: format!("Do {name}."),
        name: Some(name.into()),
        agent: Some("a".into()),
        model: None,
        effort: None,
        project: None,
        folder: None,
        alone: false,
        copy: false,
        part: Some(name.into()),
        follows: None,
        computer: None,
        bring: false,
    };
    let had = w.got.len();
    w.send(Up::Get { id: 0, get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want }) });
    w.until("it is started", |w| w.got.len() > had).await;
}

/// Three helpers and two places. Whoever asks first has one, so it is known only once two have begun: first those, then the
/// one that waits.
async fn settled(w: &mut Window, boss: ThingId, works: &mut [Program; 2]) -> (Vec<ThingId>, ThingId) {
    for it in works {
        it.begin().await;
    }
    let of = |w: &Window| w.things.values().filter(|it| it.from == Some(boss)).map(|it| it.id).collect::<Vec<_>>();
    w.until("all three are there", |w| of(w).len() == 3).await;
    let all = of(w);
    for id in &all {
        w.look_at(*id).await;
    }
    let runs = |w: &Window, id: ThingId| w.all(id).any(|it| w.sent_of(it) == Some(Sent::Taken));
    let has = |w: &Window| all.iter().filter(|id| runs(w, **id)).count() == 2;
    w.until("two have begun and one waits", |w| has(w) && w.things.values().any(|it| it.waits)).await;
    let (two, rest): (Vec<_>, Vec<_>) = all.iter().copied().partition(|id| runs(w, *id));
    w.until("it is the third that waits", |w| w.thing(rest[0]).waits).await;
    (two, rest[0])
}

||||||| d0ad81d337
=======
/// `p` starts a helper of its own.
async fn starts(w: &mut Window, p: &Program, name: &str) {
    let want = Want::Start {
        words: format!("Do {name}."),
        name: Some(name.into()),
        agent: Some("a".into()),
        model: None,
        effort: None,
        project: None,
        alone: false,
        copy: false,
        part: Some(name.into()),
    };
    let had = w.got.len();
    w.send(Up::Get { id: 0, get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want }) });
    w.until("it is started", |w| w.got.len() > had).await;
}

/// Three helpers and two places. Whoever asks first has one, so it is known only once two have begun: first those, then the
/// one that waits.
async fn settled(w: &mut Window, boss: ThingId, works: &mut [Program; 2]) -> (Vec<ThingId>, ThingId) {
    for it in works {
        it.begin().await;
    }
    let of = |w: &Window| w.things.values().filter(|it| it.from == Some(boss)).map(|it| it.id).collect::<Vec<_>>();
    w.until("all three are there", |w| of(w).len() == 3).await;
    let all = of(w);
    for id in &all {
        w.look_at(*id).await;
    }
    let runs = |w: &Window, id: ThingId| w.all(id).any(|it| w.sent_of(it) == Some(Sent::Taken));
    let has = |w: &Window| all.iter().filter(|id| runs(w, **id)).count() == 2;
    w.until("two have begun and one waits", |w| has(w) && w.things.values().any(|it| it.waits)).await;
    let (two, rest): (Vec<_>, Vec<_>) = all.iter().copied().partition(|id| runs(w, *id));
    w.until("it is the third that waits", |w| w.thing(rest[0]).waits).await;
    (two, rest[0])
}

>>>>>>> as-it-was
/// It breaks when a helper just got its place and nobody told it yet.
#[tokio::test]
async fn a_helper_that_got_its_place_as_nova_broke_begins_once() {
    static FREE: AtomicBool = AtomicBool::new(false);
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    fn helpers(_: &mut Room, _: usize) -> Option<usize> {
        ASKED.fetch_add(1, SeqCst);
        Some(usize::from(FREE.load(SeqCst)))
    }
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = Limits { helpers, ..Limits::default() };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let boss = w.thread_with(pick_of("a")).await;
    w.say(boss, "Many things to do").await;
    let mut p = programs.next().await;
    p.begin().await;
    let want = |name: &str| Want::Start {
        words: format!("Do {name}."),
        name: Some(name.into()),
        agent: Some("a".into()),
        model: None,
        effort: None,
        project: None,
        folder: None,
        alone: false,
        copy: false,
        part: Some(name.into()),
        follows: None,
        computer: None,
        bring: false,
    };
    let asks = |name: &str| Up::Get {
        id: 0,
        get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want: want(name) }),
    };
    for name in ["One", "Two"] {
        let had = w.got.len();
        w.send(asks(name));
        w.until("it is started", |w| w.got.len() > had).await;
    }
    let (_one, _two) = (programs.next().await, programs.next().await);
    breaks(folder.path(), "helpers", 1);
    // Who says that it waits asks once more by itself. Until that is over there is no room, or it would have its place from
    // that and nothing would break. Should one ask later still, the next one tries.
    let broke = || fs::read_to_string(folder.path().join("breaks-helpers")).ok().as_deref() != Some("1");
    let mut all = vec![];
    for n in 3.. {
        assert!(n < 8, "nothing broke for any of them");
        FREE.store(false, SeqCst);
        w.send(asks(&format!("Number {n}")));
        w.until("it waits", |w| w.things.values().any(|it| it.waits)).await;
        let last = w.things.values().find(|it| it.waits).unwrap().id;
        let mut asked = 0;
        while asked != ASKED.load(SeqCst) {
            asked = ASKED.load(SeqCst);
            w.wait(300).await;
        }
        FREE.store(true, SeqCst);
        let mut program = programs.next().await;
        let key = program.begin().await;
        program.tell(Event::Ended(Some(key), Why::Done)).await;
        w.until("it is done", |w| !w.thing(last).waits && !w.busy(last)).await;
        assert!(programs.none(), "it was started twice");
        all.push(program);
        if broke() {
            break;
        }
    }
    assert!(folder.path().join("again-helpers").exists());
}
<<<<<<< the-base

/// A helper asks for its place itself, and gives one to whoever stands in line with it. Then it breaks.
#[tokio::test]
async fn a_helper_that_broke_as_it_gave_places_begins_once_and_so_do_the_others() {
    static FREE: AtomicBool = AtomicBool::new(false);
    fn helpers(_: &mut Room, _: usize) -> Option<usize> {
        Some(if FREE.load(SeqCst) { 2 } else { 0 })
    }
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = Limits { helpers, ..Limits::default() };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let boss = w.thread_with(pick_of("a")).await;
    w.say(boss, "Many things to do").await;
    let mut p = programs.next().await;
    p.begin().await;
    let again = folder.path().join("again-helpers");
    breaks(folder.path(), "helpers", 1);
    starts(&mut w, &p, "One").await;
    let _one = programs.next().await;
    assert!(again.exists());
    fs::remove_file(&again).unwrap();

    starts(&mut w, &p, "Two").await;
    let _two = programs.next().await;
    starts(&mut w, &p, "Three").await;
    w.until("the third waits", |w| w.things.values().any(|it| it.waits)).await;
    breaks(folder.path(), "helpers", 1);
    FREE.store(true, SeqCst);
    starts(&mut w, &p, "Four").await;
    let mut both = [programs.next().await, programs.next().await];
    for it in &mut both {
        let key = it.begin().await;
        it.tell(Event::Ended(Some(key), Why::Done)).await;
    }
    let boss_only = |w: &Window| w.things.values().filter(|it| it.from.is_some()).filter(|it| it.waits).count() == 0;
    w.until("nobody waits", boss_only).await;
    assert!(again.exists());
    assert!(programs.none(), "one was started twice");
}

const BROKE: &str = "Nova broke here. Send again.";

/// Nobody had the message yet, so its session begins again by itself. When that breaks too, the person decides.
#[tokio::test]
async fn a_session_that_breaks_before_its_message_goes_begins_again_once() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    breaks(folder.path(), "messages", 1);
    let item = w.say(thing, "Good morning").await;
    let mut p = programs.next().await;
    p.answer("And to you.").await;
    w.ended(thing, 1).await;
    assert_eq!((w.ends(thing), w.sent(item)), (vec![Why::Done], Some(Sent::Taken)));
    assert!(folder.path().join("again-messages").exists());

    breaks(folder.path(), "messages", 2);
    let item = w.say(thing, "What is new?").await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing)[1], Why::Failed(BROKE.into()));
    assert_eq!((w.busy(thing), w.sent(item)), (false, Some(Sent::NotSent)));
    w.ok(Act::SendAgain { item }).await;
    let mut p = programs.next().await;
    p.answer("Nothing.").await;
    w.ended(thing, 3).await;
    assert_eq!(w.words(thing), ["And to you.", "Nothing."]);
}

/// In the middle of its turn: that is over and says why. Its place is for the next, and the session goes on when one writes.
#[tokio::test]
async fn a_session_that_breaks_in_its_turn_says_so_and_leaves_its_place() {
    fn helpers(_: &mut Room, _: usize) -> Option<usize> {
        Some(0)
    }
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = Limits { helpers, ..Limits::default() };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let boss = w.thread_with(pick_of("a")).await;
    w.say(boss, "Many things to do").await;
    let mut p = programs.next().await;
    p.begin().await;
    for name in ["One", "Two", "Three"] {
        starts(&mut w, &p, name).await;
    }
    let mut works = [programs.next().await, programs.next().await];
    let (two, third) = settled(&mut w, boss, &mut works).await;

    breaks(folder.path(), "turns", 1);
    works[0].tell(Event::Words { part: "1".into(), more: "I look.".into() }).await;
    // It has the place of the one that broke.
    let mut last = programs.next().await;
    let key = last.begin().await;
    w.until("it says so", |w| two.iter().any(|id| w.ends(*id) == [Why::Failed(BROKE.into())])).await;
    let broken = *two.iter().find(|id| !w.ends(**id).is_empty()).unwrap();
    w.until("the one rests and the other works", |w| !w.busy(broken) && !w.thing(third).waits).await;
    last.end(key, Why::Done).await;

    w.say(broken, "Go on").await;
    let mut anew = programs.next().await;
    anew.answer("Here I am.").await;
    w.ended(broken, 2).await;
    assert_eq!(w.words(broken).last(), Some(&"Here I am."));
}

/// The one who takes over goes first, so it is the one that counts. What waits behind it was never tried.
#[tokio::test]
async fn a_session_that_breaks_twice_as_another_takes_over_rests_and_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut first), (b, mut second)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "Good morning").await;
    let mut p = first.next().await;
    p.begin().await;
    let waits = w.say_to(thing, "And then this", "b").await;
    breaks(folder.path(), "messages", 2);
    w.ok(Act::Switch { thing, pick: pick_of("b") }).await;
    let rests = |w: &Window| w.ends(thing).last() == Some(&Why::Failed(BROKE.into())) && !w.busy(thing);
    w.until("it says so and rests", rests).await;
    assert_eq!(w.sent(waits), Some(Sent::NotSent));
    w.ok(Act::SendAgain { item: waits }).await;
    second.next().await.answer("Done.").await;
    w.until("it goes on", |w| w.words(thing).last() == Some(&"Done.") && !w.busy(thing)).await;
}

/// What the person sends again is a new try, whatever became of the one before.
#[tokio::test]
async fn a_message_that_is_sent_again_begins_again_by_itself_once_more() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    a.broken.store(true, SeqCst);
    breaks(folder.path(), "messages", 1);
    let item = w.say(thing, "Good morning").await;
    w.ended(thing, 1).await;
    assert_eq!((w.ends(thing), w.sent(item)), (vec![Why::Failed("Not signed in.".into())], Some(Sent::NotSent)));
    a.broken.store(false, SeqCst);
    breaks(folder.path(), "messages", 1);
    w.ok(Act::SendAgain { item }).await;
    programs.next().await.answer("And to you.").await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing)[1], Why::Done);
}

#[tokio::test]
async fn a_memory_that_was_being_shortened_as_nova_broke_is_as_before_and_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "say Hello").await;
    w.ended(thing, 1).await;
    breaks(folder.path(), "turns", 1);
    w.ok(Act::Shorten { thing }).await;
    let says = "The memory of the agent is as before: Nova broke here.";
    w.until("it says so", |w| w.notes(thing) == [says] && !w.busy(thing)).await;
    w.say(thing, "say Again").await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["Hello", "Again"]);
}

/// Nova breaks in a turn while nothing can be kept: another program has the file. The session says so as soon as it can.
#[tokio::test]
async fn a_session_that_breaks_while_nothing_can_be_kept_says_so_later() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "say half\nsleep 500\nsay unseen\nwait").await;
    w.until("the first half", |w| w.words(thing).last() == Some(&"half")).await;
    let other = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
    other.busy_timeout(Duration::from_secs(5)).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    std::fs::write(folder.path().join("breaks-turns"), "1").unwrap();
    // Longer than Nova waits for the file at one time.
    w.wait(8_000).await;
    assert!(w.ends(thing).is_empty());
    other.execute_batch("ROLLBACK").unwrap();
    let broke = Why::Failed("Nova broke here. Send again.".into());
    w.until("it says so", |w| w.ends(thing).first() == Some(&broke) && !w.busy(thing)).await;
    w.say(thing, "say good again").await;
    w.until("it goes on", |w| w.words(thing).last() == Some(&"good again") && !w.busy(thing)).await;
}

/// The person writes before Nova could note that it broke. Then both are told in the order in which they were kept.
#[tokio::test]
async fn who_writes_before_nova_could_say_that_it_broke_sees_no_older_state_after_that() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "say half\nsleep 500\nsay unseen\nwait").await;
    w.until("the first half", |w| w.words(thing).last() == Some(&"half")).await;
    let other = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
    other.busy_timeout(Duration::from_secs(5)).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    std::fs::write(folder.path().join("breaks-turns"), "1").unwrap();
    // It tried once for five seconds, and tries again two seconds later.
    w.wait(6_500).await;
    other.execute_batch("ROLLBACK").unwrap();
    // The window itself breaks when a row goes back in time.
    let item = w.say(thing, "say on").await;
    let broke = Why::Failed("Nova broke here. Send again.".into());
    // They were for the turn that broke, so they are not sent, and say so.
    w.until("it says so", |w| w.ends(thing).first() == Some(&broke) && !w.busy(thing)).await;
    assert_eq!(w.sent(item), Some(Sent::NotSent));
    w.say(thing, "say good again").await;
    w.until("it goes on", |w| w.words(thing).last() == Some(&"good again") && !w.busy(thing)).await;
}
||||||| d0ad81d337
=======

/// A helper asks for its place itself, and gives one to whoever stands in line with it. Then it breaks.
#[tokio::test]
async fn a_helper_that_broke_as_it_gave_places_begins_once_and_so_do_the_others() {
    static FREE: AtomicBool = AtomicBool::new(false);
    fn helpers(_: &mut Room, _: usize) -> Option<usize> {
        Some(if FREE.load(SeqCst) { 2 } else { 0 })
    }
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = Limits { helpers, ..Limits::default() };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let boss = w.thread_with(pick_of("a")).await;
    w.say(boss, "Many things to do").await;
    let mut p = programs.next().await;
    p.begin().await;
    let again = folder.path().join("again-helpers");
    breaks(folder.path(), "helpers", 1);
    starts(&mut w, &p, "One").await;
    let _one = programs.next().await;
    assert!(again.exists());
    fs::remove_file(&again).unwrap();

    starts(&mut w, &p, "Two").await;
    let _two = programs.next().await;
    starts(&mut w, &p, "Three").await;
    w.until("the third waits", |w| w.things.values().any(|it| it.waits)).await;
    breaks(folder.path(), "helpers", 1);
    FREE.store(true, SeqCst);
    starts(&mut w, &p, "Four").await;
    let mut both = [programs.next().await, programs.next().await];
    for it in &mut both {
        let key = it.begin().await;
        it.tell(Event::Ended(Some(key), Why::Done)).await;
    }
    let boss_only = |w: &Window| w.things.values().filter(|it| it.from.is_some()).filter(|it| it.waits).count() == 0;
    w.until("nobody waits", boss_only).await;
    assert!(again.exists());
    assert!(programs.none(), "one was started twice");
}

const BROKE: &str = "Nova broke here. Send again.";

/// Nobody had the message yet, so its session begins again by itself. When that breaks too, the person decides.
#[tokio::test]
async fn a_session_that_breaks_before_its_message_goes_begins_again_once() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    breaks(folder.path(), "messages", 1);
    let item = w.say(thing, "Good morning").await;
    let mut p = programs.next().await;
    p.answer("And to you.").await;
    w.ended(thing, 1).await;
    assert_eq!((w.ends(thing), w.sent(item)), (vec![Why::Done], Some(Sent::Taken)));
    assert!(folder.path().join("again-messages").exists());

    breaks(folder.path(), "messages", 2);
    let item = w.say(thing, "What is new?").await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing)[1], Why::Failed(BROKE.into()));
    assert_eq!((w.busy(thing), w.sent(item)), (false, Some(Sent::NotSent)));
    w.ok(Act::SendAgain { item }).await;
    let mut p = programs.next().await;
    p.answer("Nothing.").await;
    w.ended(thing, 3).await;
    assert_eq!(w.words(thing), ["And to you.", "Nothing."]);
}

/// In the middle of its turn: that is over and says why. Its place is for the next, and the session goes on when one writes.
#[tokio::test]
async fn a_session_that_breaks_in_its_turn_says_so_and_leaves_its_place() {
    fn helpers(_: &mut Room, _: usize) -> Option<usize> {
        Some(0)
    }
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = Limits { helpers, ..Limits::default() };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let boss = w.thread_with(pick_of("a")).await;
    w.say(boss, "Many things to do").await;
    let mut p = programs.next().await;
    p.begin().await;
    for name in ["One", "Two", "Three"] {
        starts(&mut w, &p, name).await;
    }
    let mut works = [programs.next().await, programs.next().await];
    let (two, third) = settled(&mut w, boss, &mut works).await;

    breaks(folder.path(), "turns", 1);
    works[0].tell(Event::Words { part: "1".into(), more: "I look.".into() }).await;
    // It has the place of the one that broke.
    let mut last = programs.next().await;
    let key = last.begin().await;
    w.until("it says so", |w| two.iter().any(|id| w.ends(*id) == [Why::Failed(BROKE.into())])).await;
    let broken = *two.iter().find(|id| !w.ends(**id).is_empty()).unwrap();
    w.until("the one rests and the other works", |w| !w.busy(broken) && !w.thing(third).waits).await;
    last.end(key, Why::Done).await;

    w.say(broken, "Go on").await;
    let mut anew = programs.next().await;
    anew.answer("Here I am.").await;
    w.ended(broken, 2).await;
    assert_eq!(w.words(broken).last(), Some(&"Here I am."));
}

/// The one who takes over goes first, so it is the one that counts. What waits behind it was never tried.
#[tokio::test]
async fn a_session_that_breaks_twice_as_another_takes_over_rests_and_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut first), (b, mut second)) = (Puppet::new("a", Duration::ZERO), Puppet::new("b", Duration::ZERO));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "Good morning").await;
    let mut p = first.next().await;
    p.begin().await;
    let waits = w.say_to(thing, "And then this", "b").await;
    breaks(folder.path(), "messages", 2);
    w.ok(Act::Switch { thing, pick: pick_of("b") }).await;
    let rests = |w: &Window| w.ends(thing).last() == Some(&Why::Failed(BROKE.into())) && !w.busy(thing);
    w.until("it says so and rests", rests).await;
    assert_eq!(w.sent(waits), Some(Sent::NotSent));
    w.ok(Act::SendAgain { item: waits }).await;
    second.next().await.answer("Done.").await;
    w.until("it goes on", |w| w.words(thing).last() == Some(&"Done.") && !w.busy(thing)).await;
}

/// What the person sends again is a new try, whatever became of the one before.
#[tokio::test]
async fn a_message_that_is_sent_again_begins_again_by_itself_once_more() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    a.broken.store(true, SeqCst);
    breaks(folder.path(), "messages", 1);
    let item = w.say(thing, "Good morning").await;
    w.ended(thing, 1).await;
    assert_eq!((w.ends(thing), w.sent(item)), (vec![Why::Failed("Not signed in.".into())], Some(Sent::NotSent)));
    a.broken.store(false, SeqCst);
    breaks(folder.path(), "messages", 1);
    w.ok(Act::SendAgain { item }).await;
    programs.next().await.answer("And to you.").await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing)[1], Why::Done);
}

#[tokio::test]
async fn a_memory_that_was_being_shortened_as_nova_broke_is_as_before_and_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "say Hello").await;
    w.ended(thing, 1).await;
    breaks(folder.path(), "turns", 1);
    w.ok(Act::Shorten { thing }).await;
    let says = "The memory of the agent is as before: Nova broke here.";
    w.until("it says so", |w| w.notes(thing) == [says] && !w.busy(thing)).await;
    w.say(thing, "say Again").await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["Hello", "Again"]);
}
>>>>>>> as-it-was
