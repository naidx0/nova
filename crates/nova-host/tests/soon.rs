//! Whoever writes in a new tab finds the agent ready when they press Enter: its program starts with the first letters. One
//! at most waits like that, and nothing is left of one that nobody needed.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_host::Limits;
use nova_model::*;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::time::{Instant, sleep, timeout};

const NONE: Duration = Duration::ZERO;

fn limits() -> Limits {
    let long = Duration::from_secs(60);
    Limits {
        start: Duration::from_secs(5),
        quiet: long,
        idle: long,
        hold: long,
        page: long,
        soon: long,
        spare: || true,
        ..Limits::default()
    }
}

fn host(folder: &Path, agents: &[&Arc<Puppet>]) -> Here {
    Here::with(folder, agents, limits())
}

/// A new tab, with what is chosen in it.
async fn tab(w: &mut Window, pick: Pick) -> Soon {
    Soon { thing: ThingId::new(), workspace: w.workspace().await, pick }
}

fn writes(w: &Window, soon: &Soon) {
    w.send(Up::Soon(Some(soon.clone())));
}

/// Enter.
async fn sends(w: &mut Window, soon: &Soon, text: &str) {
    let Soon { thing: id, workspace, pick } = soon.clone();
    w.ok(Act::Make { id, workspace, kind: Kind::Thread { pick: Some(pick) }, name: None }).await;
    w.look_at(id).await;
    w.say(id, text).await;
}

#[tokio::test]
async fn the_first_message_goes_to_the_program_that_waits_for_it() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host_ = host(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let soon = tab(&mut w, pick_of("a")).await;
    writes(&w, &soon);
    let mut p = programs.next().await;
    writes(&w, &soon);
    w.wait(100).await;
    assert!(w.things.values().all(|t| t.id != soon.thing), "a session that nobody made is in the list");
    sends(&mut w, &soon, "Hello").await;
    p.answer("Here I am.").await;
    w.until("the answer", |w| w.words(soon.thing) == ["Here I am."]).await;
    w.say(soon.thing, "And now?").await;
    p.answer("Still here.").await;
    w.ended(soon.thing, 2).await;
    assert!(programs.none(), "it was started twice");
    // What it said before there was a thread is not lost: the next one goes on with the same talk.
    drop(host_);
    let _host = host(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(soon.thing).await;
    w.say(soon.thing, "Do you remember?").await;
    assert_eq!(programs.next().await.resume.as_deref(), Some("a-talk"));
}

#[tokio::test]
async fn another_choice_ends_it_and_starts_another() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = host(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let mut soon = tab(&mut w, pick_of("a")).await;
    writes(&w, &soon);
    let mut p = of_a.next().await;
    soon.pick = pick_of("b");
    writes(&w, &soon);
    p.gone().await;
    let mut p = of_b.next().await;
    soon.pick.effort = Some("high".into());
    writes(&w, &soon);
    p.gone().await;
    let mut p = of_b.next().await;
    soon.workspace = w.workspace().await;
    writes(&w, &soon);
    p.gone().await;
    let mut p = of_b.next().await;
    w.ok(Act::Rights(Rights::All)).await;
    writes(&w, &soon);
    w.wait(100).await;
    assert!(of_b.none() && !p.is_gone(), "nothing was chosen anew");
    // The tab is closed.
    w.send(Up::Soon(None));
    p.gone().await;
    w.wait(100).await;
    assert!(of_a.none() && of_b.none());
    sends(&mut w, &soon, "Hello").await;
    of_b.next().await.answer("Here I am.").await;
    w.until("the answer", |w| w.words(soon.thing) == ["Here I am."]).await;
}

#[tokio::test]
async fn never_more_than_one_waits() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = host(folder.path(), &[&a]);
    let (mut one, mut two) = (Window::open(folder.path()), Window::open(folder.path()));
    let first = tab(&mut one, pick_of("a")).await;
    writes(&one, &first);
    let mut p = programs.next().await;
    let second = tab(&mut two, pick_of("a")).await;
    writes(&two, &second);
    p.gone().await;
    let mut p = programs.next().await;
    // It is not that window's any more.
    one.send(Up::Soon(None));
    one.wait(100).await;
    assert!(!p.is_gone());
    drop(two);
    p.gone().await;
    sends(&mut one, &first, "Hello").await;
    programs.next().await.answer("Here I am.").await;
    one.until("the answer", |w| w.words(first.thing) == ["Here I am."]).await;
}

#[tokio::test]
async fn left_alone_it_ends_and_every_word_keeps_it() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits { soon: Duration::from_millis(600), ..limits() });
    let mut w = Window::open(folder.path());
    let soon = tab(&mut w, pick_of("a")).await;
    writes(&w, &soon);
    let mut p = programs.next().await;
    for _ in 0..4 {
        w.wait(300).await;
        assert!(!p.is_gone(), "somebody still writes");
        writes(&w, &soon);
    }
    let since = Instant::now();
    p.gone().await;
    assert!(since.elapsed() > Duration::from_millis(400), "{:?}", since.elapsed());
    assert!(programs.none());
    writes(&w, &soon);
    programs.next().await;
}

/// Memory runs short while somebody writes a long first message.
#[tokio::test]
async fn where_memory_is_short_it_waits_as_long_for_whoever_writes() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host =
        Here::with(folder.path(), &[&a], Limits { short: |_| true, tight: Duration::from_millis(300), ..limits() });
    let mut w = Window::open(folder.path());
    let soon = tab(&mut w, pick_of("a")).await;
    writes(&w, &soon);
    let mut p = programs.next().await;
    w.wait(1_000).await;
    assert!(!p.is_gone(), "somebody still writes");
    sends(&mut w, &soon, "hello").await;
    p.answer("hello").await;
    w.ended(soon.thing, 1).await;
    assert!(programs.none(), "it had to start once more");
}

#[tokio::test]
async fn none_waits_where_it_leaves_a_trace_or_there_is_no_room() {
    for (seen, spare) in [(true, true), (false, false)] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        a.leaves_a_trace.store(seen, SeqCst);
        let spare = if spare { || true } else { || false };
        let _host = Here::with(folder.path(), &[&a], Limits { spare, ..limits() });
        let mut w = Window::open(folder.path());
        let soon = tab(&mut w, pick_of("a")).await;
        writes(&w, &soon);
        w.wait(300).await;
        assert!(programs.none(), "leaves a trace: {seen}");
        sends(&mut w, &soon, "Hello").await;
        programs.next().await.answer("Here I am.").await;
        w.until("the answer", |w| w.words(soon.thing) == ["Here I am."]).await;
    }
}

#[tokio::test]
async fn a_message_that_comes_before_the_program_is_ready_waits_for_that_one() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    a.slow.store(500, SeqCst);
    let _host = host(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let soon = tab(&mut w, pick_of("a")).await;
    writes(&w, &soon);
    sleep(Duration::from_millis(150)).await;
    sends(&mut w, &soon, "Hello").await;
    writes(&w, &soon);
    w.send(Up::Soon(None));
    programs.next().await.answer("Here I am.").await;
    w.until("the answer", |w| w.words(soon.thing) == ["Here I am."]).await;
    assert!(programs.none(), "it was started twice");
}

/// A computer can take its time to say how much room it has. Enter does not wait for that.
#[tokio::test]
async fn nobody_waits_for_the_look_whether_there_is_room() {
    static GO: AtomicBool = AtomicBool::new(false);
    static BACK: AtomicBool = AtomicBool::new(false);
    // It ends by itself, too: else a message that waits for it would never come, and neither would the end of this test.
    fn slow() -> bool {
        let until = std::time::Instant::now() + LONG_ENOUGH / 2;
        while !GO.load(SeqCst) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        BACK.store(true, SeqCst);
        true
    }
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits { spare: slow, ..limits() });
    let mut w = Window::open(folder.path());
    let soon = tab(&mut w, pick_of("a")).await;
    writes(&w, &soon);
    sends(&mut w, &soon, "Hello").await;
    let mut p = programs.next().await;
    p.answer("Here I am.").await;
    w.until("the answer", |w| w.words(soon.thing) == ["Here I am."]).await;
    assert!(!BACK.load(SeqCst), "the message waited for the look");
    GO.store(true, SeqCst);
    w.until("the look is over", |_| BACK.load(SeqCst)).await;
    w.wait(300).await;
    assert!(programs.none(), "it was started twice");
}

/// Other rights make it begin anew. What is remembered does not: no session is told that.
#[tokio::test]
async fn what_changed_while_it_waited_it_knows_all_the_same() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let starts = || told(folder.path()).iter().filter(|line| line.starts_with("start ")).count();
    let mut count = 0;
    for changes in [None, Some(Act::Rights(Rights::Asks)), Some(remember("Red is the colour of the house."))] {
        let soon = tab(&mut w, pick("fine")).await;
        writes(&w, &soon);
        count += 1;
        w.until("the program", |_| starts() == count).await;
        if let Some(act) = changes {
            count += usize::from(matches!(act, Act::Rights(_)));
            w.ok(act).await;
        }
        sends(&mut w, &soon, "say Hello").await;
        w.until("the answer", |w| w.words(soon.thing) == ["Hello"]).await;
        assert_eq!(starts(), count);
    }
    let all = told(folder.path());
    assert!(!all.iter().any(|line| line.contains("Red is the colour of the house.")), "{all:?}");
    assert!(all.iter().any(|line| line == "rights Asks"), "{all:?}");
}

/// A session that was worked in, whose agent rested out of sight and is gone. Somebody looks at it again.
async fn rested(w: &mut Window, programs: &mut Programs, agent: &str) -> Soon {
    let pick = pick_of(agent);
    let thing = w.thread_with(pick.clone()).await;
    w.say(thing, "Hello").await;
    let mut p = programs.next().await;
    p.answer("Here I am.").await;
    w.ended(thing, 1).await;
    w.send(Up::Close { thing });
    p.gone().await;
    w.look_at(thing).await;
    Soon { thing, workspace: w.things[&thing].workspace, pick }
}

fn rests() -> Limits {
    Limits { unseen: Duration::from_millis(200), ..limits() }
}

/// What stands in the talk and in the row of it, to see that nothing came of a program that nobody needed.
fn stands(w: &Window, thing: ThingId) -> String {
    format!("{:?} {:?} {:?}", w.things[&thing], w.words(thing), w.notes(thing))
}

/// In a new tab that was so already. In a session one waited for the start at each message after a rest.
#[tokio::test]
async fn whoever_writes_in_a_session_has_its_agent_back_before_they_send() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    // It is in its history already, so that one leaves a trace says nothing here.
    a.leaves_a_trace.store(true, SeqCst);
    let _host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    let soon = rested(&mut w, &mut programs, "a").await;
    let before = stands(&w, soon.thing);
    writes(&w, &soon);
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"), "it knows what was said");
    writes(&w, &soon);
    w.wait(300).await;
    assert_eq!(stands(&w, soon.thing), before, "nobody said anything yet");
    w.say(soon.thing, "And now?").await;
    p.answer("Still here.").await;
    w.ended(soon.thing, 2).await;
    assert_eq!(w.words(soon.thing), ["Here I am.", "Still here."]);
    assert!(programs.none(), "it was started twice");
}

/// One that takes seconds to begin. The message comes meanwhile, and waits for that one.
#[tokio::test]
async fn a_message_waits_for_the_agent_that_comes_back() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    let soon = rested(&mut w, &mut programs, "a").await;
    a.slow.store(800, SeqCst);
    writes(&w, &soon);
    sleep(Duration::from_millis(400)).await;
    let since = Instant::now();
    w.say(soon.thing, "And now?").await;
    writes(&w, &soon);
    let mut p = programs.next().await;
    assert!(since.elapsed() < Duration::from_millis(700), "it began anew: {:?}", since.elapsed());
    p.answer("Still here.").await;
    w.ended(soon.thing, 2).await;
    assert!(programs.none(), "it was started twice");
}

/// Somebody typed and went away, or another tab is what they write in now.
#[tokio::test]
async fn an_agent_that_came_back_for_nobody_goes_and_leaves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits { soon: Duration::from_millis(600), ..rests() });
    let mut w = Window::open(folder.path());
    let first = rested(&mut w, &mut programs, "a").await;
    let second = rested(&mut w, &mut programs, "a").await;
    w.look_at(first.thing).await;
    let before = [&first, &second].map(|it| stands(&w, it.thing));
    writes(&w, &first);
    programs.next().await.gone().await;
    writes(&w, &first);
    let mut one = programs.next().await;
    writes(&w, &second);
    one.gone().await;
    let mut two = programs.next().await;
    w.send(Up::Soon(None));
    two.gone().await;
    w.wait(200).await;
    assert_eq!([&first, &second].map(|it| stands(&w, it.thing)), before);
    assert!(programs.none());
}

/// Why it cannot start is said to who sends, and not to who types.
#[tokio::test]
async fn an_agent_that_cannot_come_back_says_so_at_the_message() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    let soon = rested(&mut w, &mut programs, "a").await;
    let before = stands(&w, soon.thing);
    a.broken.store(true, SeqCst);
    a.most.store(0, SeqCst);
    writes(&w, &soon);
    w.until("it tried", |_| a.most.load(SeqCst) == 1 && a.starts.load(SeqCst) == 0).await;
    w.wait(400).await;
    assert_eq!(stands(&w, soon.thing), before);
    a.broken.store(false, SeqCst);
    w.say(soon.thing, "And now?").await;
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"), "it lost what it knew");
    p.answer("Still here.").await;
    w.ended(soon.thing, 2).await;
}

/// None begins for a session that works, for another agent than the one of the session, or where there is no room.
#[tokio::test]
async fn none_comes_back_where_one_is_or_where_there_is_no_room() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    static ROOM: AtomicBool = AtomicBool::new(false);
    let _host = Here::with(folder.path(), &[&a, &b], Limits { spare: || ROOM.load(SeqCst), ..rests() });
    let mut w = Window::open(folder.path());
    let soon = rested(&mut w, &mut of_a, "a").await;
    writes(&w, &soon);
    w.wait(300).await;
    assert!(of_a.none(), "there is no room");
    ROOM.store(true, SeqCst);
    writes(&w, &Soon { pick: pick_of("b"), ..soon.clone() });
    w.wait(300).await;
    assert!(of_a.none() && of_b.none(), "that one was never here");
    w.say(soon.thing, "And now?").await;
    let mut p = of_a.next().await;
    let key = p.begin().await;
    writes(&w, &soon);
    w.wait(300).await;
    p.words(&key, "Still here.").await;
    p.end(key, Why::Done).await;
    w.ended(soon.thing, 2).await;
    writes(&w, &soon);
    w.wait(300).await;
    assert!(of_a.none() && !p.is_gone(), "one is there");
}

fn said(w: &Window, thing: ThingId) -> String {
    format!("{:?} {:?} {:?}", w.words(thing), w.notes(thing), w.things[&thing].mark)
}

/// The engine is killed while the agent starts for the first letter, and once more right after that.
#[tokio::test]
async fn a_kill_while_an_agent_comes_back_loses_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    let soon = rested(&mut w, &mut programs, "a").await;
    let before = said(&w, soon.thing);
    a.slow.store(300, SeqCst);
    writes(&w, &soon);
    w.until("it starts", |_| a.starts.load(SeqCst) == 1).await;
    drop(host);
    a.slow.store(0, SeqCst);
    let host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    w.look_at(soon.thing).await;
    w.until("its row", |w| w.things.contains_key(&soon.thing)).await;
    assert_eq!(said(&w, soon.thing), before);
    while !programs.none() {}
    writes(&w, &soon);
    assert_eq!(programs.next().await.resume.as_deref(), Some("a-talk"));
    drop(host);
    let _host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    w.look_at(soon.thing).await;
    w.until("its row", |w| w.things.contains_key(&soon.thing)).await;
    assert_eq!(said(&w, soon.thing), before);
    w.say(soon.thing, "And now?").await;
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"));
    p.answer("Still here.").await;
    w.ended(soon.thing, 2).await;
}

fn remember(text: &str) -> Act {
    Act::Remember { id: MemoryId::new(), text: text.into(), folder: None, at: None }
}

/// The plan is used up: the message waits for the next stretch, and so does its program. Where memory is short each has only
/// what it was asked for.
#[tokio::test]
async fn none_comes_back_when_its_plan_is_used_up_or_memory_is_short() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    static SHORT: AtomicBool = AtomicBool::new(false);
    let _host = Here::with(folder.path(), &[&a], Limits { short: |_| SHORT.load(SeqCst), ..rests() });
    let mut w = Window::open(folder.path());
    let soon = rested(&mut w, &mut programs, "a").await;
    SHORT.store(true, SeqCst);
    // The engine looks for that every second or so.
    w.wait(3_000).await;
    writes(&w, &soon);
    w.wait(400).await;
    assert!(programs.none(), "memory is short");
    SHORT.store(false, SeqCst);
    w.wait(3_000).await;
    writes(&w, &soon);
    let mut p = programs.next().await;
    let span = health::Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(i64::MAX) };
    p.tell(nova_agents::Event::Used(vec![span], String::new())).await;
    w.wait(200).await;
    w.send(Up::Soon(None));
    p.gone().await;
    writes(&w, &soon);
    w.wait(400).await;
    assert!(programs.none(), "its plan is used up");
    let new = tab(&mut w, pick_of("a")).await;
    writes(&w, &new);
    w.wait(400).await;
    assert!(programs.none(), "also in a new tab");
}

/// An answer that came while nobody looked, and its agent has gone since.
async fn unread(w: &mut Window, programs: &mut Programs) -> ThingId {
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "Hello").await;
    w.send(Up::Close { thing });
    let mut p = programs.next().await;
    p.answer("Here I am.").await;
    w.until("the answer", |w| w.things[&thing].mark == Mark::Fresh).await;
    p.gone().await;
    thing
}

/// As the window says it when it stands in front.
async fn opens(w: &mut Window, thing: ThingId) {
    w.look_at(thing).await;
    w.ok(Act::Seen { id: thing }).await;
    w.until("it is read", |w| w.things[&thing].mark == Mark::Seen).await;
}

/// How long one reads at least. An agent is back within that.
const READS: Duration = Duration::from_millis(2_500);

/// Who opens a new answer mostly writes next. Its agent began with the first letter, and whoever sent one word or put something
/// in waited for that.
#[tokio::test]
async fn whoever_opens_a_new_answer_has_its_agent_back_while_they_read() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    let thing = unread(&mut w, &mut programs).await;
    opens(&mut w, thing).await;
    let before = stands(&w, thing);
    let mut p = timeout(READS, programs.next()).await.expect("they read, and it is not there yet");
    assert_eq!(p.resume.as_deref(), Some("a-talk"), "it knows what was said");
    w.wait(300).await;
    assert_eq!(stands(&w, thing), before, "nobody said anything yet");
    w.say(thing, "And now?").await;
    p.answer("Still here.").await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["Here I am.", "Still here."]);
    assert!(programs.none(), "it was started twice");
}

/// It rests there as one that never went: whoever writes a word and takes it out again keeps it, and so does who thinks for long.
#[tokio::test]
async fn one_that_came_back_for_who_reads_stays_as_long_as_they_read() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let (soon, idle) = (Duration::from_millis(600), Duration::from_secs(6));
    let _host = Here::with(folder.path(), &[&a], Limits { soon, idle, ..rests() });
    let mut w = Window::open(folder.path());
    let thing = unread(&mut w, &mut programs).await;
    opens(&mut w, thing).await;
    let mut p = timeout(READS, programs.next()).await.expect("they read, and it is not there yet");
    w.wait(1_500).await;
    assert!(!p.is_gone(), "they read for longer than one waits for a word");
    writes(&w, &Soon { thing, workspace: w.things[&thing].workspace, pick: pick_of("a") });
    w.wait(300).await;
    w.send(Up::Soon(None));
    w.wait(1_000).await;
    assert!(!p.is_gone() && programs.none(), "they still read");
    w.send(Up::Close { thing });
    p.gone().await;
}

/// Whoever goes through them with the keys reads one of them, and only that one begins. Never do two of them wait.
#[tokio::test]
async fn whoever_goes_through_new_answers_starts_only_the_one_that_they_read() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    let mut all = vec![];
    for _ in 0..4 {
        all.push(unread(&mut w, &mut programs).await);
    }
    for thing in &all {
        opens(&mut w, *thing).await;
        if thing != all.last().unwrap() {
            w.wait(100).await;
            w.send(Up::Close { thing: *thing });
        }
    }
    let mut p = timeout(READS, programs.next()).await.expect("they read, and it is not there yet");
    w.wait(1_500).await;
    assert!(programs.none(), "one that they passed began, too");
    let more = unread(&mut w, &mut programs).await;
    assert!(!p.is_gone(), "they can still see it");
    opens(&mut w, more).await;
    timeout(READS, p.gone()).await.expect("two wait");
    programs.next().await;
}

/// What came long ago is only read, and what was read already is looked up. Nobody begins for that.
#[tokio::test]
async fn an_answer_from_long_ago_or_one_that_was_read_starts_nobody() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let (news, idle) = (Duration::from_millis(1_500), Duration::from_millis(600));
    let _host = Here::with(folder.path(), &[&a], Limits { news, idle, ..rests() });
    let mut w = Window::open(folder.path());
    let thing = unread(&mut w, &mut programs).await;
    opens(&mut w, thing).await;
    timeout(READS, programs.next()).await.expect("they read, and it is not there yet").gone().await;
    w.send(Up::Close { thing });
    opens(&mut w, thing).await;
    let old = unread(&mut w, &mut programs).await;
    w.wait(1_600).await;
    opens(&mut w, old).await;
    w.wait(READS.as_millis() as u64).await;
    assert!(programs.none(), "somebody began");
}

/// One waits for what somebody writes elsewhere. It does not go because they look at another answer meanwhile.
#[tokio::test]
async fn a_new_answer_takes_no_agent_from_who_writes() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits { unseen: Duration::from_secs(4), ..limits() });
    let mut w = Window::open(folder.path());
    let news = unread(&mut w, &mut programs).await;
    let soon = tab(&mut w, pick_of("a")).await;
    writes(&w, &soon);
    let mut p = programs.next().await;
    opens(&mut w, news).await;
    timeout(READS, programs.next()).await.expect("they read, and it is not there yet");
    w.wait(300).await;
    assert!(!p.is_gone(), "it went while they wrote");
    sends(&mut w, &soon, "Hello").await;
    p.answer("Here I am.").await;
    w.ended(soon.thing, 1).await;
}

/// Its plan is used up, nobody is signed in there, or memory is short: then it begins for a message at most, and says nothing.
#[tokio::test]
async fn a_new_answer_starts_nobody_who_could_not_answer() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    static SHORT: AtomicBool = AtomicBool::new(true);
    let _host = Here::with(folder.path(), &[&a], Limits { short: |_| SHORT.load(SeqCst), ..rests() });
    let mut w = Window::open(folder.path());
    let first = unread(&mut w, &mut programs).await;
    let second = unread(&mut w, &mut programs).await;
    // The engine looks for that every second or so.
    w.wait(3_000).await;
    opens(&mut w, first).await;
    let before = stands(&w, first);
    w.wait(READS.as_millis() as u64).await;
    assert!(programs.none(), "memory is short");
    assert_eq!(stands(&w, first), before);
    SHORT.store(false, SeqCst);
    w.wait(3_000).await;
    w.say(first, "And now?").await;
    let mut p = programs.next().await;
    let span = health::Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(i64::MAX) };
    p.tell(nova_agents::Event::Used(vec![span], String::new())).await;
    p.answer("Still here.").await;
    w.ended(first, 2).await;
    opens(&mut w, second).await;
    let before = stands(&w, second);
    w.wait(READS.as_millis() as u64).await;
    assert!(programs.none(), "its plan is used up");
    assert_eq!(stands(&w, second), before);
}

/// A look at its program said that nobody is signed in there, or it is not on this computer any more. Who writes hears that at
/// their message, and who only reads hears nothing.
#[tokio::test]
async fn a_new_answer_starts_nobody_where_nobody_is_signed_in() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], rests());
    let mut w = Window::open(folder.path());
    let (first, second) = (unread(&mut w, &mut programs).await, unread(&mut w, &mut programs).await);
    a.broken.store(true, SeqCst);
    a.most.store(0, SeqCst);
    opens(&mut w, first).await;
    let before = stands(&w, first);
    w.until("it tried", |_| a.most.load(SeqCst) == 1 && a.starts.load(SeqCst) == 0).await;
    w.wait(400).await;
    assert_eq!(stands(&w, first), before);
    a.broken.store(false, SeqCst);
    a.out.store(true, SeqCst);
    w.send(Up::Get { id: 5, get: Get::Agents });
    let out = |it: &Got| matches!(it, Got::Agents(all) if all.iter().any(|it| it.signed_in == Some(false)));
    w.until("the look at it", |w| w.got.iter().any(out)).await;
    opens(&mut w, second).await;
    let before = stands(&w, second);
    w.wait(READS.as_millis() as u64).await;
    assert!(programs.none(), "nobody is signed in there");
    assert_eq!(stands(&w, second), before);
}

/// The person signed out in Nova, or gave the session to another agent after that answer, and that one knows nothing of the talk.
#[tokio::test]
async fn a_new_answer_starts_nobody_who_is_not_the_one_that_gave_it() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = Here::with(folder.path(), &[&a, &b], rests());
    let mut w = Window::open(folder.path());
    let (first, second) = (unread(&mut w, &mut of_a).await, unread(&mut w, &mut of_a).await);
    w.ok(Act::Pick { id: first, pick: pick_of("b") }).await;
    opens(&mut w, first).await;
    w.wait(READS.as_millis() as u64).await;
    assert!(of_a.none() && of_b.none(), "the other one was never here");
    w.ok(Act::Account(DoAccount::SignsOut { agent: "a".into() })).await;
    opens(&mut w, second).await;
    w.wait(READS.as_millis() as u64).await;
    assert!(of_a.none(), "they signed out");
}

/// Less than a gigabyte is free, or memory is short: nobody begins for who only reads. So none goes before its time either, for it
/// would not be back.
#[tokio::test]
async fn where_none_could_come_back_none_goes_soon() {
    let limits = || Limits { unseen: Duration::from_secs(4), fresh: Duration::from_millis(300), ..limits() };
    for (why, limits) in
        [("no room", Limits { spare: || false, ..limits() }), ("short", Limits { short: |_| true, ..limits() })]
    {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::with(folder.path(), &[&a], limits);
        let mut w = Window::open(folder.path());
        // They come late to this one, so the next would go soon.
        let late = unread(&mut w, &mut programs).await;
        opens(&mut w, late).await;
        w.wait(READS.as_millis() as u64).await;
        assert!(programs.none(), "{why}: somebody began");
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "Hello").await;
        w.send(Up::Close { thing });
        let mut p = programs.next().await;
        p.answer("Here I am.").await;
        w.until("the answer", |w| w.things[&thing].mark == Mark::Fresh).await;
        w.wait(1_500).await;
        assert!(!p.is_gone(), "{why}: it went, and would not come back");
    }
}

/// The agent of the answer that they open is still there. It did not come back for that, so it does not go when another one does.
#[tokio::test]
async fn one_that_was_still_there_stays_when_another_comes_back() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits { unseen: Duration::from_secs(4), ..limits() });
    let mut w = Window::open(folder.path());
    let gone = unread(&mut w, &mut programs).await;
    let there = w.thread_with(pick_of("a")).await;
    w.say(there, "Hello").await;
    w.send(Up::Close { thing: there });
    let mut p = programs.next().await;
    p.answer("Here I am.").await;
    w.until("the answer", |w| w.things[&there].mark == Mark::Fresh).await;
    opens(&mut w, there).await;
    w.wait(1_300).await;
    w.send(Up::Close { thing: there });
    opens(&mut w, gone).await;
    timeout(READS, programs.next()).await.expect("they read, and it is not there yet");
    w.wait(300).await;
    assert!(!p.is_gone(), "whoever goes back to it waits for its start");
}
