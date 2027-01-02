//! Many helpers of one session: how each stands, how many run at once, in which order, and what their session hears. Their
//! programs are moved by hand, and how much room there is each test says itself.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_host::{Limits, load::Room};
use nova_model::{
    health::Span,
    tools::{Use, Want},
    *,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::time::Instant;

const NONE: Duration = Duration::ZERO;

fn limits(helpers: fn(&mut Room, usize) -> Option<usize>) -> Limits {
    Limits { helpers, ..Limits::default() }
}

fn here(folder: &Path, agents: &[&Arc<Puppet>], helpers: fn(&mut Room, usize) -> Option<usize>) -> Here {
    Here::by(folder, agents, limits(helpers), Some(("nova".into(), vec!["mcp".into()])))
}

/// A session at work that can order helpers.
struct Boss {
    thing: ThingId,
    p: Program,
    key: String,
}

impl Boss {
    async fn new(w: &mut Window, programs: &mut Programs) -> Self {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "Many things to do").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        Self { thing, p, key }
    }

    async fn uses(&self, w: &mut Window, want: Want) -> String {
        let (before, no) = (w.got.len(), w.no.len());
        w.send(Up::Get { id: 0, get: Get::Use(Use { proof: self.p.proof.clone(), id: uuid::Uuid::now_v7(), want }) });
        w.until("an answer to a tool", |w| w.got.len() > before || w.no.len() > no).await;
        match w.got.get(before) {
            Some(Got::Used { text, .. }) => text.clone(),
            _ => format!("No: {}", w.no[no].words),
        }
    }

    async fn starts(&self, w: &mut Window, name: &str, agent: &str) -> ThingId {
        self.starts_with(w, start(name, agent)).await
    }

    async fn starts_with(&self, w: &mut Window, want: Want) -> ThingId {
        let known: Vec<_> = w.things.keys().copied().collect();
        let said = self.uses(w, want).await;
        assert!(said.starts_with("Started"), "{said}");
        let new = |w: &Window| {
            w.things.values().find(|it| it.from == Some(self.thing) && !known.contains(&it.id)).map(|it| it.id)
        };
        w.until("the helper", |w| new(w).is_some()).await;
        let id = new(w).unwrap();
        w.look_at(id).await;
        id
    }

    async fn ends(&self) {
        self.p.end(self.key.clone(), Why::Done).await;
    }
}

fn start(name: &str, agent: &str) -> Want {
    Want::Start {
        words: format!("Do {name}."),
        name: Some(name.into()),
        agent: Some(agent.into()),
        model: None,
        effort: None,
        project: None,
        folder: None,
        alone: false,
        copy: false,
        part: Some("All of it".into()),
        follows: None,
        computer: None,
        bring: false,
    }
}

/// Which one it is, by its order. Then it is at work.
async fn does(p: &mut Program) -> (String, String) {
    let told = p.hear().await;
    let Tell::Say { key, text, .. } = told else { panic!("not a message: {told:?}") };
    p.tell(Event::Began(Some(key.clone()))).await;
    let name = text.split("\nDo ").nth(1).and_then(|it| it.split('.').next()).unwrap_or(&text).to_owned();
    (name, key)
}

/// Its program goes as soon as it is done. Whoever writes to it had it begun, and ended in the same moment, with each letter.
#[tokio::test]
async fn a_helper_that_somebody_writes_to_is_there_for_their_message() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let limits = Limits { spare: || true, soon: Duration::from_secs(60), ..limits(|_, _| Some(8)) };
    let _host = Here::by(folder.path(), &[&a, &b], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut of_a).await;
    let thing = boss.starts(&mut w, "Till", "b").await;
    let mut p = of_b.next().await;
    p.answer("Done.").await;
    w.ended(thing, 1).await;
    p.gone().await;
    let soon = Soon { thing, workspace: w.things[&thing].workspace, pick: pick_of("b") };
    w.send(Up::Soon(Some(soon.clone())));
    let mut p = of_b.next().await;
    w.wait(600).await;
    assert!(!p.is_gone(), "it ended at once");
    w.say(thing, "And the stock?").await;
    p.answer("That too.").await;
    w.ended(thing, 2).await;
    assert!(of_b.none(), "it began twice");
    p.gone().await;
}

fn waits(w: &Window) -> usize {
    w.things.values().filter(|it| it.waits).count()
}

#[tokio::test]
async fn forty_are_ordered_and_six_work_at_once_in_order_and_none_twice() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, at| Some(6_usize.saturating_sub(at)));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let mut all = vec![];
    for n in 0..40 {
        all.push(boss.starts(&mut w, &format!("part {n}"), "a").await);
    }
    let mut live = std::collections::VecDeque::new();
    let mut order = vec![];
    for _ in 0..6 {
        let mut p = programs.next().await;
        let (name, key) = does(&mut p).await;
        order.push(name);
        live.push_back((p, key));
    }
    w.until("34 that wait", |w| waits(w) == 34).await;
    w.wait(300).await;
    assert!(programs.none(), "a seventh one began");
    let last = w.thing(all[39]);
    assert_eq!(
        (last.fares(last.touched), &*last.line, last.busy()),
        (Fares::Waits, "Waits for room, 33 before it", true)
    );
    assert_eq!(last.part.as_deref(), Some("All of it"));
    while let Some((p, key)) = live.pop_front() {
        assert!(live.len() < 6);
        p.words("w", "It is so.").await;
        p.end(key, Why::Done).await;
        if order.len() < 40 {
            let mut p = programs.next().await;
            assert!(live.iter().filter(|it| !it.0.is_gone()).count() < 6, "a seventh one began");
            let (name, key) = does(&mut p).await;
            order.push(name);
            live.push_back((p, key));
        }
    }
    // The first six begin together, and each after them when one ends.
    order[..6].sort();
    assert_eq!(order, (0..40).map(|n| format!("part {n}")).collect::<Vec<_>>());
    w.until("all done", |w| all.iter().all(|it| w.thing(*it).fares(0) == Fares::Done)).await;
    assert!(programs.none() && all.iter().all(|it| w.ends(*it) == [Why::Done]));
}

/// The rows stand in the order in which they were started, and so do those who wait. The first one is slow to ask.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_place_goes_to_who_was_started_first_and_not_to_who_asks_first() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(0));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    std::fs::write(folder.path().join("holds-places"), "One").unwrap();
    let mut all = vec![];
    for name in ["one", "two", "three"] {
        all.push(boss.starts(&mut w, name, "a").await);
    }
    let mut p = programs.next().await;
    assert_eq!(does(&mut p).await.0, "two");
    w.until("the third waits", |w| w.thing(all[2]).waits).await;
    std::fs::remove_file(folder.path().join("holds-places")).unwrap();
    let mut p = programs.next().await;
    assert_eq!(does(&mut p).await.0, "one");
    w.wait(300).await;
    assert!(programs.none() && w.thing(all[2]).waits);
}

/// Both ask at the same time, and the one behind it has the place given to it. So it has one, whoever gave it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_place_that_another_one_asked_for_in_the_same_moment_stays() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(0));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    std::fs::write(folder.path().join("holds-gives"), "Two").unwrap();
    let mut all = vec![];
    for name in ["one", "two", "three"] {
        all.push(boss.starts(&mut w, name, "a").await);
    }
    let mut p = programs.next().await;
    assert_eq!(does(&mut p).await.0, "one");
    w.until("the third waits", |w| w.thing(all[2]).waits).await;
    std::fs::remove_file(folder.path().join("holds-gives")).unwrap();
    let mut p = programs.next().await;
    assert_eq!(does(&mut p).await.0, "two");
    w.wait(300).await;
    assert!(programs.none() && w.thing(all[2]).waits);
}

/// It has its program, something runs on in that, and it woke by itself. So it needs no place, whoever is started after it.
#[tokio::test]
async fn one_that_woke_by_itself_never_stands_in_line_and_can_be_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(0));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "one", "a").await;
    let mut p = programs.next().await;
    let (_, key) = does(&mut p).await;
    p.tell(Event::Left(1, vec!["Count the files".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(one, 1).await;
    // As long as their programs are there they work.
    let mut work = vec![];
    for name in ["two", "three"] {
        boss.starts(&mut w, name, "a").await;
        let mut p = programs.next().await;
        assert_eq!(does(&mut p).await.0, name);
        work.push(p);
    }
    p.tell(Event::Began(None)).await;
    w.until("it woke", |w| w.busy(one)).await;
    let (_, mut act) = say(one, "And the phone, too");
    if let Act::Say { how, pick, .. } = &mut act {
        (*how, *pick) = (How::Next, Some(pick_of("a")));
    }
    w.ok(act).await;
    let four = boss.starts(&mut w, "four", "a").await;
    w.until("the fourth waits", |w| w.thing(four).waits).await;
    w.wait(300).await;
    assert!(!w.thing(one).waits, "{}", w.thing(one).line);
    w.ok(Act::Stop { thing: one }).await;
    assert_eq!(p.hear().await, Tell::Stop);
}

#[tokio::test]
async fn those_that_are_deleted_at_work_leave_their_places_to_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(0));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let mut all = vec![];
    for name in ["one", "two", "three", "four"] {
        all.push(boss.starts(&mut w, name, "a").await);
    }
    let mut works = vec![];
    for _ in 0..2 {
        let mut p = programs.next().await;
        does(&mut p).await;
        works.push(p);
    }
    w.until("two wait", |w| waits(w) == 2).await;
    for id in &all[..2] {
        w.ok(Act::Delete { id: *id }).await;
    }
    let mut next = vec![does(&mut programs.next().await).await.0, does(&mut programs.next().await).await.0];
    next.sort();
    assert_eq!(next, ["four", "three"]);
}

#[tokio::test]
async fn two_work_however_full_the_computer_is_and_the_third_begins_when_there_is_room() {
    static ROOM: AtomicBool = AtomicBool::new(false);
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(usize::from(ROOM.load(SeqCst))));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let mut all = vec![];
    for name in ["one", "two", "three"] {
        all.push(boss.starts(&mut w, name, "a").await);
    }
    let _two = (programs.next().await, programs.next().await);
    w.until("the third waits", |w| w.thing(all[2]).waits).await;
    w.wait(300).await;
    assert!(programs.none());
    // Nobody ends. It looks by itself.
    ROOM.store(true, SeqCst);
    let since = Instant::now();
    let mut p = programs.next().await;
    assert!(since.elapsed() < Duration::from_secs(8), "{:?}", since.elapsed());
    assert_eq!(does(&mut p).await.0, "three");
    w.until("it waits no more", |w| !w.thing(all[2]).waits && w.thing(all[2]).did.is_some()).await;
}

#[tokio::test]
async fn one_whose_plan_is_used_up_waits_for_that_and_the_others_go_past_it() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = here(folder.path(), &[&a, &b], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let until = w.things[&boss.thing].touched + 3_000;
    let span = Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(until) };
    boss.p.tell(Event::Used(vec![span], String::new())).await;
    // Said before the start is heard.
    boss.p.words("w", "I start them").await;
    w.until("its words", |w| w.words(boss.thing) == ["I start them"]).await;
    let one = boss.starts(&mut w, "one", "a").await;
    let two = boss.starts(&mut w, "two", "b").await;
    assert_eq!(does(&mut others.next().await).await.0, "two");
    w.until("it says for what", |w| w.thing(one).waits && w.thing(one).limit == Some(AtLimit { until: Some(until) }))
        .await;
    assert!(programs.none() && !w.thing(two).waits);
    assert_eq!(w.thing(one).line, "Waits for the limit of its plan");
    assert_eq!(does(&mut programs.next().await).await.0, "one");
    w.until("it is at work", |w| !w.thing(one).waits && w.thing(one).limit.is_none()).await;
}

/// The person looks at a helper that waits for its plan, and gives it to another agent there. That one has the order once. When
/// it cannot begin the helper waits again, and whoever started it hears nothing of that.
#[tokio::test]
async fn a_helper_that_waits_for_its_plan_goes_on_with_another_agent_or_waits_again() {
    for broken in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let _host = here(folder.path(), &[&a, &b], |_, _| Some(9));
        let mut w = Window::open(folder.path());
        let boss = Boss::new(&mut w, &mut programs).await;
        let until = w.things[&boss.thing].touched + 3_600_000;
        let span = Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(until) };
        boss.p.tell(Event::Used(vec![span], String::new())).await;
        boss.p.words("w", "I start them").await;
        w.until("its words", |w| w.words(boss.thing) == ["I start them"]).await;
        let one = boss.starts(&mut w, "one", "a").await;
        let waits = |w: &Window| w.thing(one).waits && w.thing(one).limit == Some(AtLimit { until: Some(until) });
        w.until("it waits", waits).await;
        w.look_at(one).await;
        b.broken.store(broken, std::sync::atomic::Ordering::SeqCst);
        w.ok(Act::Switch { thing: one, pick: pick_of("b") }).await;
        if broken {
            w.until("why, and it waits again", |w| w.notes(one).len() == 1 && waits(w)).await;
            w.wait(500).await;
            assert!(waits(&w) && w.busy(one) && programs.none(), "{:?}", w.thing(one));
            assert_eq!(w.thing(one).kind, Kind::Thread { pick: Some(pick_of("a")) });
        } else {
            let mut q = others.next().await;
            let (name, key) = does(&mut q).await;
            assert_eq!(name, "one");
            q.words("w", "It is done.").await;
            q.end(key, Why::Done).await;
            w.until("it is over", |w| !w.busy(one)).await;
            assert_eq!((programs.none(), others.none(), w.thing(one).limit), (true, true, None));
        }
    }
}

/// Its plan is said to be used up before it begins, and the person chose who goes on then.
#[tokio::test]
async fn a_helper_goes_on_by_itself_with_the_one_that_was_chosen_for_that() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = here(folder.path(), &[&a, &b], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    w.ok(Act::Account(DoAccount::Then { agent: "a".into(), to: Some(pick_of("b")) })).await;
    let until = w.things[&boss.thing].touched + 3_600_000;
    let span = Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(until) };
    boss.p.tell(Event::Used(vec![span], String::new())).await;
    boss.p.words("w", "I start them").await;
    w.until("its words", |w| w.words(boss.thing) == ["I start them"]).await;
    let one = boss.starts(&mut w, "one", "a").await;
    w.look_at(one).await;
    let mut q = others.next().await;
    let (name, key) = does(&mut q).await;
    assert_eq!(name, "one");
    q.words("w", "It is done.").await;
    q.end(key, Why::Done).await;
    w.until("it is over", |w| !w.busy(one)).await;
    assert_eq!((w.notes(one), w.thing(one).limit), (vec!["The plan of a is used up. b goes on."], None));
    assert!(programs.none() && others.none());
}

#[tokio::test]
async fn those_that_wait_are_still_in_line_after_the_engine_was_killed() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = here(folder.path(), &[&a], |_, _| Some(0));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    for n in 0..5 {
        boss.starts(&mut w, &format!("part {n}"), "a").await;
    }
    let mut old = vec![programs.next().await, programs.next().await];
    for p in &mut old {
        does(p).await;
    }
    w.until("three that wait", |w| waits(w) == 3).await;
    drop(host);
    drop(old);
    let _host = here(folder.path(), &[&a], |_, _| Some(0));
    w.until("the host again", |w| w.starts.len() == 2).await;
    // Their session was cut off as well, and may be there again among them.
    let (mut order, mut work) = (vec![], vec![]);
    while order.len() < 3 {
        let mut p = programs.next().await;
        let (name, key) = does(&mut p).await;
        if !(name.starts_with("part") && name.len() < 8) {
            p.end(key, Why::Done).await;
            continue;
        }
        order.push(name);
        work.push((p, key));
        // Until both have begun: a program can be slow to start, and then the next one is there before it.
        if order.len() > 1 {
            for (p, key) in work.drain(..) {
                p.end(key, Why::Done).await;
            }
        }
    }
    // The first two begin together.
    order[..2].sort();
    assert_eq!(order, ["part 2", "part 3", "part 4"]);
    w.until("nobody waits", |w| waits(w) == 0).await;
}

/// A computer with four processors. This is said of it: so much of 16 GB is in use, and so much of all processors.
fn full(used: f32, busy: f32) -> health::Load {
    health::Load { busy, cores: 4, used, all: 16.0, net: [0.0; 2], disk: None }
}

/// The rule itself, on a computer that has no memory for another one.
fn no_memory(room: &mut Room, at: usize) -> Option<usize> {
    Some(room.fits_in(full(14.8, 0.2), at))
}

/// Two are at work, and these wait for memory, the first of them in front.
async fn stand_in_line(
    folder: &Path,
    a: &Arc<Puppet>,
    programs: &mut Programs,
    names: &[&str],
) -> (Here, Window, Boss, Vec<(Program, String)>, Vec<ThingId>) {
    let host = here(folder, &[a], no_memory);
    let mut w = Window::open(folder);
    let boss = Boss::new(&mut w, programs).await;
    let mut works = vec![];
    for name in ["first", "second"] {
        boss.starts(&mut w, name, "a").await;
        let mut p = programs.next().await;
        let (_, key) = does(&mut p).await;
        works.push((p, key));
    }
    let mut all = vec![];
    for name in names {
        all.push(boss.starts(&mut w, name, "a").await);
    }
    w.until("they wait", |w| all.iter().all(|it| w.thing(*it).waits)).await;
    (host, w, boss, works, all)
}

/// The next one, when it starts within a moment.
async fn soon(programs: &mut Programs) -> Option<Program> {
    tokio::time::timeout(Duration::from_millis(300), programs.next()).await.ok()
}

fn lines(w: &Window, all: &[ThingId]) -> Vec<String> {
    all.iter().map(|it| w.thing(*it).line.clone()).collect()
}

const FOR_MEMORY: [&str; 4] = [
    "Waits for memory",
    "Waits for memory, 1 before it",
    "Waits for memory, 2 before it",
    "Waits for memory, 3 before it",
];

/// An agent that only rests gives its memory to one that waits for it, the longest rest first. Not one that somebody looks at.
#[tokio::test]
async fn whoever_rests_goes_before_one_that_waits_for_memory() {
    static FREE: AtomicBool = AtomicBool::new(false);
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let fits =
        |room: &mut Room, at: usize| Some(room.fits_in(full(if FREE.load(SeqCst) { 12.0 } else { 14.8 }, 0.2), at));
    let _host = here(folder.path(), &[&a], fits);
    let mut w = Window::open(folder.path());
    let mut rest = vec![];
    for n in 0..3 {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "A small thing").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        p.end(key, Why::Done).await;
        w.ended(thing, 1).await;
        if n > 0 {
            w.send(Up::Close { thing });
        }
        rest.push(p);
    }
    let boss = Boss::new(&mut w, &mut programs).await;
    let mut works = vec![];
    for name in ["first", "second"] {
        boss.starts(&mut w, name, "a").await;
        works.push(programs.next().await);
    }
    w.wait(300).await;
    assert!(rest.iter().all(|it| !it.events.is_closed()), "nobody waits for memory yet");
    let third = boss.starts(&mut w, "third", "a").await;
    tokio::time::timeout(Duration::from_secs(4), rest[1].events.closed())
        .await
        .expect("the one that rested longest goes");
    assert!(!rest[0].events.is_closed(), "somebody looks at that one");
    assert!(!rest[2].events.is_closed(), "only one waits");
    FREE.store(true, SeqCst);
    let mut p = tokio::time::timeout(Duration::from_secs(4), programs.next()).await.expect("there is memory now");
    assert_eq!(does(&mut p).await.0, "third");
    w.until("it is at work", |w| !w.thing(third).waits).await;
}

/// Two come into the line at the same moment, so neither is alone in it when it looks for room. They are looked at again all the
/// same: both begin as soon as there is memory, although nobody ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_that_stand_in_line_at_the_same_moment_begin_when_there_is_memory() {
    static FREE: AtomicBool = AtomicBool::new(false);
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let fits =
        |room: &mut Room, at: usize| Some(room.fits_in(full(if FREE.load(SeqCst) { 12.0 } else { 14.8 }, 0.2), at));
    let _host = here(folder.path(), &[&a], fits);
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let mut works = vec![];
    for name in ["first", "second"] {
        boss.starts(&mut w, name, "a").await;
        works.push(programs.next().await);
    }
    std::fs::write(folder.path().join("holds-gives"), "One").unwrap();
    let one = boss.starts(&mut w, "one", "a").await;
    let two = boss.starts(&mut w, "two", "a").await;
    w.until("the second one waits", |w| w.thing(two).waits).await;
    std::fs::remove_file(folder.path().join("holds-gives")).unwrap();
    w.until("both wait", |w| lines(w, &[one, two]) == FOR_MEMORY[..2]).await;
    w.wait(300).await;
    assert!(programs.none(), "there is no memory yet");
    FREE.store(true, SeqCst);
    let mut began = vec![];
    for _ in 0..2 {
        let next = tokio::time::timeout(Duration::from_secs(15), programs.next());
        works.push(next.await.expect("there is memory now"));
        began.push(does(works.last_mut().unwrap()).await.0);
    }
    began.sort();
    assert_eq!(began, ["one", "two"]);
}

/// What is missing and how many are before it. That changes with the computer, and at once when one of them is over.
#[tokio::test]
async fn the_line_says_what_is_missing_and_how_many_are_before_it() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let fits = |room: &mut Room, at: usize| {
        Some(room.fits_in(if BUSY.load(SeqCst) { full(4.0, 1.0) } else { full(14.8, 0.2) }, at))
    };
    let _host = here(folder.path(), &[&a], fits);
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let (mut works, mut all) = (vec![], vec![]);
    for n in 0..6 {
        let id = boss.starts(&mut w, &format!("part {n}"), "a").await;
        if n < 2 {
            let mut p = programs.next().await;
            let (_, key) = does(&mut p).await;
            works.push((p, key));
        } else {
            all.push(id);
        }
    }
    w.until("each says its place", |w| lines(w, &all) == FOR_MEMORY).await;
    assert!(all.iter().all(|it| w.thing(*it).lacks == Some(Lacks::Memory)));
    // One in the middle is stopped. Nobody waits for the next look at the computer.
    let since = Instant::now();
    w.ok(Act::Stop { thing: all.remove(1) }).await;
    w.until("those behind it moved up", |w| lines(w, &all) == FOR_MEMORY[..3]).await;
    assert!(since.elapsed() < Duration::from_secs(3), "{:?}", since.elapsed());
    w.ok(Act::Delete { id: all.remove(1) }).await;
    w.until("and again", |w| lines(w, &all) == FOR_MEMORY[..2]).await;
    assert!(since.elapsed() < Duration::from_secs(4), "{:?}", since.elapsed());
    // Nobody ends now, and something else is missing.
    BUSY.store(true, SeqCst);
    let since = Instant::now();
    w.until("it is the processor", |w| {
        lines(w, &all) == ["Waits for the processor", "Waits for the processor, 1 before it"]
    })
    .await;
    assert!(since.elapsed() < Duration::from_secs(6), "{:?}", since.elapsed());
    assert!(all.iter().all(|it| w.thing(*it).lacks == Some(Lacks::Processor)));
    // One is done, the first of them begins, and the other one is the first.
    let (p, key) = works.remove(0);
    p.end(key, Why::Done).await;
    assert_eq!(does(&mut programs.next().await).await.0, "part 2");
    w.until("the last one is the first", |w| w.thing(all[1]).line == "Waits for the processor").await;
    let it = w.thing(all[0]);
    assert_eq!((it.waits, it.lacks), (false, None));
}

/// Whoever waits for its plan is passed by, so it is not before anybody. And who waits for room beside it is looked at as
/// often as one that is alone.
#[tokio::test]
async fn one_that_waits_for_its_plan_is_before_nobody_and_does_not_start_now() {
    static FREE: AtomicBool = AtomicBool::new(false);
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let fits =
        |room: &mut Room, at: usize| Some(room.fits_in(full(if FREE.load(SeqCst) { 12.0 } else { 14.8 }, 0.2), at));
    let _host = here(folder.path(), &[&a, &b], fits);
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let until = w.things[&boss.thing].touched + 600_000;
    let span = Span { minutes: Some(300), model: String::new(), percent: 100, until: Some(until) };
    boss.p.tell(Event::Used(vec![span], String::new())).await;
    boss.p.words("w", "I start them").await;
    w.until("its words", |w| w.words(boss.thing) == ["I start them"]).await;
    let plan = boss.starts(&mut w, "plan", "a").await;
    let mut work = vec![];
    for name in ["one", "two"] {
        boss.starts(&mut w, name, "b").await;
        let mut p = others.next().await;
        assert_eq!(does(&mut p).await.0, name);
        work.push(p);
    }
    let next = boss.starts(&mut w, "three", "b").await;
    w.until("it is the first", |w| w.thing(next).line == "Waits for memory").await;
    let it = w.thing(plan);
    assert_eq!((&*it.line, it.waits, it.lacks), ("Waits for the limit of its plan", true, None));
    let no = w.act(Act::StartNow { thing: plan, at: None }).await;
    assert!(matches!(&no, Outcome::No(no) if no.words == "Its plan is used up, so it would not come far."), "{no:?}");
    // By then it has asked for the last time by itself.
    w.wait(300).await;
    FREE.store(true, SeqCst);
    assert_eq!(does(&mut others.next().await).await.0, "three");
    assert!(w.thing(plan).waits && programs.none());
}

/// A person lets one begin. It goes past the two before it, and they wait on, each at its place. A second press is none.
#[tokio::test]
async fn a_person_starts_one_past_the_line_and_only_that_one() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let (_host, mut w, _boss, _works, mut all) =
        stand_in_line(folder.path(), &a, &mut programs, &["one", "two", "three", "four"]).await;
    let now = all.remove(2);
    // Each of them was looked at as it came. From now on nobody is, before five seconds are over.
    w.wait(300).await;
    let since = Instant::now();
    w.ok(Act::StartNow { thing: now, at: None }).await;
    assert_eq!((w.thing(now).waits, w.thing(now).lacks, &*w.thing(now).line), (false, None, "Starting"));
    let mut p = programs.next().await;
    let (name, key) = does(&mut p).await;
    assert_eq!(name, "three");
    w.until("the others are where they were", |w| lines(w, &all) == FOR_MEMORY[..3]).await;
    assert!(since.elapsed() < Duration::from_secs(3), "{:?}", since.elapsed());
    w.ok(Act::StartNow { thing: now, at: None }).await;
    w.wait(300).await;
    assert!(programs.none(), "one press, one begins");
    p.end(key, Why::Done).await;
    w.ended(now, 1).await;
    w.wait(300).await;
    assert!(programs.none() && waits(&w) == 3, "two are at work, and that is all there is room for");
    assert_eq!(w.no(Act::StartNow { thing: now, at: None }).await, NoCode::Late, "nothing waits there");
}

/// Killed right behind the press, and again while it works: it begins each time, whatever there is room for. The others
/// stand where they stood.
#[tokio::test]
async fn one_that_was_started_past_the_line_begins_after_a_kill_too() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let (host, mut w, boss, works, mut all) =
        stand_in_line(folder.path(), &a, &mut programs, &["one", "two", "three"]).await;
    w.until("each says its place", |w| lines(w, &all) == FOR_MEMORY[..3]).await;
    w.ok(Act::StartNow { thing: all[2], at: None }).await;
    let now = all.remove(2);
    drop((host, works, boss));
    while soon(&mut programs).await.is_some() {}
    let host = here(folder.path(), &[&a], no_memory);
    w.until("the host again", |w| w.starts.len() == 2).await;
    let mut there = vec![];
    let since = Instant::now();
    while !there.iter().any(|(name, _): &(String, Program)| name == "three") {
        assert!(since.elapsed() < LONG_ENOUGH, "{:?}", there.iter().map(|it| &it.0).collect::<Vec<_>>());
        let mut p = programs.next().await;
        there.push((does(&mut p).await.0, p));
    }
    // Also its order is confirmed: one of which nobody knows whether it arrived is never told a second time.
    let has_it = |w: &Window| w.all(now).any(|it| matches!(&it.body, Body::Said(it) if it.sent == Sent::Taken));
    w.until("it is at work", |w| !w.thing(now).waits && w.thing(now).did.is_some() && has_it(w)).await;
    // Those that were at work go on before them.
    w.until("the others stand where they stood", |w| lines(w, &all) == FOR_MEMORY[..2]).await;
    drop((host, there));
    while soon(&mut programs).await.is_some() {}
    // It was at work, and goes on with that once by itself. Nobody has to press again.
    let _host = here(folder.path(), &[&a], no_memory);
    w.until("the host again", |w| w.starts.len() == 3).await;
    let mut there = vec![];
    let goes_on = |w: &Window| {
        w.all(now).any(|it| matches!(&it.body, Body::Said(it) if it.text.contains("go on") && it.sent == Sent::Taken))
    };
    let since = Instant::now();
    while !goes_on(&w) {
        assert!(since.elapsed() < LONG_ENOUGH && !w.thing(now).waits, "{}", w.thing(now).line);
        w.wait(20).await;
        while let Some(mut p) = soon(&mut programs).await {
            does(&mut p).await;
            there.push(p);
        }
    }
}

/// More words for one that still stands in line, and the engine is killed: it hears its order and then those, each once.
#[tokio::test]
async fn words_for_one_in_line_wait_behind_its_order_also_over_a_kill() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = here(folder.path(), &[&a], |_, _| Some(0));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let mut last = None;
    for n in 0..3 {
        last = Some(boss.starts(&mut w, &format!("part {n}"), "a").await);
    }
    let last = last.unwrap();
    let mut old = vec![programs.next().await, programs.next().await];
    for p in &mut old {
        does(p).await;
    }
    w.until("one that waits", |w| waits(w) == 1).await;
    let to = nova_model::tools::short(last.0);
    boss.uses(
        &mut w,
        Want::Say {
            to,
            words: "And the phone, too.".into(),
            when: Default::default(),
            wait: false,
            wake: false,
            take: false,
            model: None,
        },
    )
    .await;
    w.until("both stand there", |w| orders(w, last) == [Sent::Waiting; 2]).await;
    drop(host);
    drop(old);
    let _host = here(folder.path(), &[&a], |_, _| Some(0));
    w.until("the host again", |w| w.starts.len() == 2).await;
    // Each program answers for as long as the host keeps it, however late its words come.
    let heard = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let hears = heard.clone();
    let _all = tokio::spawn(async move {
        loop {
            let (mut p, hears) = (programs.next().await, hears.clone());
            tokio::spawn(async move {
                while let Some(told) = p.told.recv().await {
                    let (Tell::Say { key, text, .. } | Tell::Steer { key, text, .. }) = told else { continue };
                    hears.lock().unwrap().push(text);
                    p.tell(Event::Began(Some(key.clone()))).await;
                    p.end(key, Why::Done).await;
                }
            });
        }
    });
    w.until("the last one at rest", |w| w.things.get(&last).is_some_and(|it| !it.busy())).await;
    let heard = heard.lock().unwrap().clone();
    let count = |what: &str| heard.iter().map(|it| it.matches(what).count()).sum::<usize>();
    assert_eq!((count("And the phone, too."), orders(&w, last)), (1, vec![Sent::Taken; 2]), "{heard:?}");
    let place = |what: &str| heard.iter().position(|it| it.contains(what));
    assert!(place("part 2") <= place("And the phone, too."), "{heard:?}");
}

/// Words wait behind what a helper does, and its program dies in the middle: it goes on, and hears them once.
#[tokio::test]
async fn words_that_wait_for_a_helper_whose_program_dies_come_once() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "one", "a").await;
    let mut p = programs.next().await;
    does(&mut p).await;
    let to = nova_model::tools::short(one.0);
    let said = boss
        .uses(
            &mut w,
            Want::Say {
                to,
                words: "And the phone, too.".into(),
                // Without this they go into its work at once, and then nobody knows whether it read them (below).
                when: tools::When::Next,
                wait: false,
                wake: false,
                take: false,
                model: None,
            },
        )
        .await;
    w.until("both stand there", |w| orders(w, one).len() == 2).await;
    drop(p);
    let mut heard = vec![];
    for _ in 0..3 {
        let Ok(mut p) = tokio::time::timeout(Duration::from_secs(4), programs.next()).await else { break };
        while let Ok(Some(told)) = tokio::time::timeout(Duration::from_millis(900), p.told.recv()).await {
            let (Tell::Say { key, text, .. } | Tell::Steer { key, text, .. }) = told else { continue };
            p.tell(Event::Began(Some(key.clone()))).await;
            p.end(key, Why::Done).await;
            heard.push(text);
        }
        if !w.busy(one) {
            break;
        }
    }
    w.wait(200).await;
    let count = |what: &str| heard.iter().map(|it| it.matches(what).count()).sum::<usize>();
    assert_eq!(count("And the phone, too."), 1, "{said} {:?} {heard:?}", orders(&w, one));
    assert!(!w.busy(one));
}

/// It dies twice, so nobody says those words to it any more. Its session hears that.
#[tokio::test]
async fn a_session_hears_that_its_helper_never_got_its_later_words() {
    later_words_to_one_that_dies(tools::When::Next, "and never got what you said to it later", Sent::NotSent).await;
}

/// They went into its work, and nobody knows whether it read them before it died.
#[tokio::test]
async fn a_session_hears_that_its_helper_may_not_have_read_its_later_words() {
    later_words_to_one_that_dies(
        tools::When::default(),
        "and may not have read what you said to it later",
        Sent::Unsure,
    )
    .await;
}

async fn later_words_to_one_that_dies(when: tools::When, says: &str, sent: Sent) {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "one", "a").await;
    let mut p = programs.next().await;
    does(&mut p).await;
    rests(&mut w, &boss).await;
    drop(p);
    let mut p = programs.next().await;
    p.begin().await;
    w.say(boss.thing, "Tell it about the phone").await;
    hears(&mut boss).await;
    let to = nova_model::tools::short(one.0);
    boss.uses(
        &mut w,
        Want::Say { to, words: "And the phone, too.".into(), when, wait: false, wake: false, take: false, model: None },
    )
    .await;
    boss.ends().await;
    w.until("the boss rests", |w| w.ends(boss.thing).len() == 2).await;
    drop(p);
    let text = hears(&mut boss).await;
    assert!(text.contains("was cut off twice") && text.contains(says), "{text}");
    w.until("it says so itself", |w| orders(w, one).last() == Some(&sent)).await;
    w.wait(300).await;
    assert_eq!((orders(&w, one).last(), programs.none()), (Some(&sent), true));
}

#[tokio::test]
async fn one_that_waits_can_be_stopped_or_deleted_and_never_begins() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(0));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let mut all = vec![];
    for n in 0..5 {
        all.push(boss.starts(&mut w, &format!("part {n}"), "a").await);
    }
    let (mut one, _two) = (programs.next().await, programs.next().await);
    w.until("three that wait", |w| waits(w) == 3).await;
    let said = boss.uses(&mut w, Want::Find { words: String::new() }).await;
    assert_eq!(said.matches("waits for room").count(), 3, "{said}");
    w.ok(Act::Stop { thing: all[2] }).await;
    w.until("it is stopped", |w| !w.busy(all[2])).await;
    let it = w.thing(all[2]);
    assert_eq!((it.fares(0), it.waits, &*it.line), (Fares::Stopped { failed: false }, false, STOPPED));
    w.assert_closed(all[2]);
    w.ok(Act::Delete { id: all[3] }).await;
    let (_, key) = does(&mut one).await;
    one.end(key, Why::Done).await;
    let mut last = programs.next().await;
    assert_eq!(does(&mut last).await.0, "part 4");
    w.wait(200).await;
    assert!(programs.none());
}

/// The person was quicker than its program. That they stopped it says more than that it never got its words.
#[tokio::test]
async fn one_stopped_before_it_got_its_words_answers_that_it_was_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(0));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    for name in ["one", "two"] {
        boss.starts(&mut w, name, "a").await;
    }
    let _work = (programs.next().await, programs.next().await);
    let late = boss.starts(&mut w, "late", "a").await;
    w.until("it waits", |w| waits(w) == 1).await;
    let to = sending(&w, boss.thing, late).1.id;
    rests(&mut w, &boss).await;
    w.ok(Act::Stop { thing: late }).await;
    let text = hears(&mut boss).await;
    assert!(text.contains("\"Late\" was stopped by the person before it began."), "{text}");
    let answers = |w: &Window| {
        w.all(boss.thing).find_map(|it| match &it.body {
            Body::Said(said) if !said.answers.is_empty() => Some(said.answers.clone()),
            _ => None,
        })
    };
    w.until("the answer", |w| answers(w).is_some()).await;
    let stopped = Answered { to, from: late, why: Some(Why::Stopped), last: None, line: STOPPED.into() };
    assert_eq!((orders(&w, late), answers(&w)), (vec![Sent::NotSent], Some(vec![stopped])));
}

/// Each sign of a helper is the truth at once: it works, asks, its program is gone.
#[tokio::test]
async fn how_a_helper_stands_is_what_its_program_does() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "one", "a").await;
    let mut p = programs.next().await;
    let (_, key) = does(&mut p).await;
    w.until("it is at work", |w| w.thing(one).did.is_some()).await;
    let did = w.thing(one).did.unwrap();
    let after = |w: &Window, ms: Ms| w.thing(one).fares(did + ms);
    assert_eq!((after(&w, 0), after(&w, SILENT)), (Fares::Works, Fares::Quiet));
    let runs = Call { tool: Tool::Run, target: "npm test".into(), state: CallState::Running, ..Call::default() };
    p.tell(Event::Call { part: "c".into(), call: runs.clone() }).await;
    w.until("a command", |w| w.thing(one).line == "Running npm test").await;
    assert_eq!(after(&w, 9 * SILENT), Fares::Works, "a command of it runs");
    // When a command printed last is written down with it, and what else changes in it is no print.
    let call = |w: &Window| {
        w.all(one).find_map(|it| if let Body::Call(it) = &it.body { Some(it.clone()) } else { None }).unwrap()
    };
    assert_eq!(call(&w).said, None);
    p.tell(Event::Call { part: "c".into(), call: Call { out: "one".into(), ..runs.clone() } }).await;
    w.until("it printed", |w| call(w).said.is_some()).await;
    let said = call(&w).said;
    w.wait(30).await;
    p.tell(Event::Call { part: "c".into(), call: Call { out: "one".into(), result: "half".into(), ..runs.clone() } })
        .await;
    w.until("something else", |w| call(w).result == "half").await;
    assert_eq!(call(&w).said, said);
    p.tell(Event::Call { part: "c".into(), call: Call { state: CallState::Done, ..runs } }).await;
    w.ok(Act::Rights(Rights::Asks)).await;
    let kind = AskKind::Permission { tool: Tool::Run, target: "rm a".into(), always: false };
    p.tell(Event::Ask {
        key: "k".into(),
        kind,
        text: "May it?".into(),
        why: String::new(),
        wants: Wants::Leave,
        helper: None,
        site: None,
    })
    .await;
    w.until("it asks", |w| w.thing(one).fares(0) == Fares::Needs).await;
    assert_eq!(w.thing(one).did, None, "it does nothing meanwhile");
    let ask = w.asks(one)[0].id;
    w.ok(Act::Answer { ask, answer: Answer::Allow }).await;
    // Steps of helpers are told four times a second. What a person did is there before the word that it is done.
    assert_eq!(w.thing(one).fares(0), Fares::Works, "it looks as if it asked again");
    assert!(matches!(p.hear().await, Tell::Answer { .. }));
    p.end(key, Why::Failed("It cannot go on.".into())).await;
    w.until("it failed", |w| w.thing(one).fares(0) == Fares::Stopped { failed: true }).await;
    assert_eq!(w.thing(one).line, "It cannot go on.");
    boss.ends().await;
}

/// Ends the turn of the boss, so that what comes next wakes it. What comes before that is over goes into the turn.
async fn rests(w: &mut Window, boss: &Boss) {
    let before = w.ends(boss.thing).len();
    boss.ends().await;
    w.until("the boss waits", |w| w.ends(boss.thing).len() > before).await;
}

/// The next message of the boss, and its key.
async fn hears(boss: &mut Boss) -> String {
    let Tell::Say { key, text, .. } = boss.p.hear().await else { panic!("not a message") };
    boss.p.tell(Event::Began(Some(key.clone()))).await;
    boss.key = key;
    text
}

#[tokio::test]
async fn ten_results_within_two_seconds_wake_the_session_once_and_are_short() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(99));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let mut all = vec![];
    for n in 0..12 {
        boss.starts(&mut w, &format!("part {n}"), "a").await;
        let mut p = programs.next().await;
        let (_, key) = does(&mut p).await;
        all.push((p, key));
    }
    rests(&mut w, &boss).await;
    let long = "Every answer says a good deal more than its session wants to pay for again at each step. ".repeat(40);
    let late = all.split_off(10);
    for (p, key) in &all {
        p.words("w", &format!("It holds. {long}\n\nOpen: the page on a phone")).await;
        p.end(key.clone(), Why::Done).await;
    }
    let text = hears(&mut boss).await;
    assert_eq!(text.matches(" is done. It says:").count(), 10, "{text}");
    assert_eq!(text.matches("\nOpen: the page on a phone").count(), 10, "{text}");
    assert!(text.len().div_ceil(4) < 2_000, "{} tokens for ten", text.len().div_ceil(4));
    let first = text.split("It says:").nth(1).unwrap().split("\nOpen:").next().unwrap();
    assert!(first.split_whitespace().count() <= 130 && first.contains("read has the rest"), "{first}");
    // One that comes while the session works goes into that turn and wakes nobody.
    let (p, key) = &late[0];
    p.words("w", "The eleventh.").await;
    p.end(key.clone(), Why::Done).await;
    let told = boss.p.hear().await;
    assert!(matches!(&told, Tell::Steer { text, .. } if text.contains("The eleventh.")), "{told:?}");
    w.wait(300).await;
    let said =
        w.all(boss.thing).filter(|it| matches!(&it.body, Body::Said(it) if it.by == Who::Agent(boss.thing))).count();
    assert_eq!(said, 2);
}

#[tokio::test]
async fn a_result_says_what_came_out_which_files_and_what_is_open() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "one", "a").await;
    let mut p = programs.next().await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!() };
    assert!(text.contains("at most 120 words") && text.contains("\"Open:\""), "it is told how: {text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    for (n, path) in ["src/pay.rs", "src/till.rs", "src/pay.rs"].iter().enumerate() {
        let call = Call { tool: Tool::Write, target: (*path).into(), state: CallState::Done, ..Call::default() };
        p.tell(Event::Call { part: format!("c{n}"), call }).await;
    }
    p.words("w", "The till rounds up now.\n\n**Open:** nothing").await;
    rests(&mut w, &boss).await;
    p.end(key, Why::Done).await;
    let since = Instant::now();
    let text = hears(&mut boss).await;
    assert!(since.elapsed() < Duration::from_millis(1_500), "nobody else is awaited, so nothing waits");
    let id = tools::short(one.0);
    assert!(
        text.contains(&format!(
            "{id} \"One\" is done. It says:\n\nThe till rounds up now.\nFiles: src/pay.rs, src/till.rs\n"
        )),
        "{text}"
    );
    assert!(!text.contains("Open:"), "{text}");
    // Its program is gone at once, without anybody waiting for it.
    p.gone().await;
    w.until("what it said stands there", |w| w.words(one).len() == 1).await;
}

#[tokio::test]
async fn a_crash_is_tried_again_once_and_that_is_said() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let (one, two, three) = (
        boss.starts(&mut w, "one", "a").await,
        boss.starts(&mut w, "two", "a").await,
        boss.starts(&mut w, "three", "a").await,
    );
    let mut all = vec![];
    for _ in 0..3 {
        let mut p = programs.next().await;
        let (name, key) = does(&mut p).await;
        all.push((name, p, key));
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    rests(&mut w, &boss).await;
    let mut all = all.into_iter();
    let ((_, p1, _), (_, p3, key), (_, p2, _)) = (all.next().unwrap(), all.next().unwrap(), all.next().unwrap());
    // Its program dies.
    drop(p1);
    let mut again = programs.next().await;
    let Tell::Say { key: k, text, .. } = again.hear().await else { panic!() };
    assert!(
        text.starts_with("Nova or your program was ended in the middle of this.") && again.resume.is_some(),
        "{text}"
    );
    w.until("the talk says so", |w| w.notes(one) == ["Its program ended in the middle, so Nova started it once more."])
        .await;
    again.tell(Event::Began(Some(k.clone()))).await;
    again.words("w", "All of it.").await;
    again.end(k, Why::Done).await;
    // One that fails with an answer is for its session to judge.
    p3.end(key, Why::Failed("The tests are red.".into())).await;
    // One that dies twice is not tried a third time.
    drop(p2);
    let mut p = programs.next().await;
    p.begin().await;
    drop(p);
    let mut text = hears(&mut boss).await;
    if !text.contains("\"Two\"") {
        boss.p.end(boss.key.clone(), Why::Done).await;
        text += &hears(&mut boss).await;
    }
    assert!(text.contains("\"One\" is done, at the second try. It says:\n\nAll of it."), "{text}");
    assert!(text.contains("\"Three\" went wrong: The tests are red."), "{text}");
    assert!(text.contains("\"Two\" was cut off twice in the middle"), "{text}");
    // Whoever reads along has a line of each, also of one that said nothing.
    let lines = |w: &Window| {
        w.all(boss.thing)
            .filter_map(|it| if let Body::Said(said) = &it.body { Some(said.answers.clone()) } else { None })
            .flatten()
            .map(|it| it.line)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let all = ["All of it.", "Cut off in the middle", "Failed: The tests are red."].map(String::from).into();
    w.until("what came of each", |w| lines(w) == all).await;
    w.until("each end", |w| (w.ends(two).len(), w.ends(three).len()) == (2, 1)).await;
    assert!(programs.none());
}

/// However many work, the windows hear of their steps four times a second at most, and never of an end too late.
#[tokio::test]
async fn steps_of_all_helpers_come_together_and_no_row_is_lost() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(99));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let (mut all, mut ids) = (vec![], vec![]);
    for n in 0..10 {
        ids.push(boss.starts(&mut w, &format!("part {n}"), "a").await);
        let mut p = programs.next().await;
        let (_, key) = does(&mut p).await;
        all.push((p, key));
    }
    w.wait(400).await;
    let mut raw = Raw::open(folder.path()).await;
    raw.say(&Up::Watch { since: None });
    let began = Instant::now();
    for n in 0..20 {
        for (p, _) in &all {
            let call =
                Call { tool: Tool::Run, target: format!("step {n}"), state: CallState::Running, ..Call::default() };
            p.tell(Event::Call { part: format!("c{n}"), call }).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let took = began.elapsed();
    let ended = Instant::now();
    for (p, key) in &all {
        p.end(key.clone(), Why::Done).await;
    }
    let (mut frames, mut known, mut done, mut has) =
        (0, 0, std::collections::HashSet::new(), std::collections::HashMap::new());
    while done.len() < 10 {
        let Down::Rows { rev, rows, anew } = raw.hear().await else { continue };
        let mut steps = false;
        for row in rows {
            let Row::Thing(it) = row else { continue };
            // One it has already may come again: it was held when the window asked for everything.
            let has = has.insert(it.id, it.rev) == Some(it.rev);
            assert!(
                anew || has || it.rev > known,
                "a window that came back with {known} would never have heard of {}",
                it.rev
            );
            if ids.contains(&it.id) {
                assert!(!done.contains(&it.id) || !it.busy(), "an old step after the end");
                steps |= it.busy() && !anew;
                if it.fares(0) == Fares::Done {
                    done.insert(it.id);
                }
            }
        }
        known = known.max(rev);
        frames += usize::from(steps);
    }
    assert!(ended.elapsed() < Duration::from_secs(2), "an end waits for nothing");
    let most = (took.as_millis() / 250) as usize + 3;
    assert!((2..=most).contains(&frames), "{frames} frames with steps in {took:?}, {most} are the most");
}

fn orders(w: &Window, thing: ThingId) -> Vec<Sent> {
    w.all(thing).filter_map(|it| if let Body::Said(said) = &it.body { Some(said.sent) } else { None }).collect()
}

/// It may have heard its order, so that is never sent again by itself: its session decides.
#[tokio::test]
async fn an_order_that_may_have_been_heard_is_not_given_a_second_time() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "one", "a").await;
    let mut p = programs.next().await;
    let Tell::Say { .. } = p.hear().await else { panic!("not a message") };
    rests(&mut w, &boss).await;
    drop(p);
    let text = hears(&mut boss).await;
    assert!(text.contains("\"One\" was cut off in the middle"), "{text}");
    w.until("nobody knows", |w| orders(w, one) == [Sent::Unsure]).await;
    w.wait(300).await;
    assert_eq!((orders(&w, one), programs.none()), (vec![Sent::Unsure], true));
}

/// It was never handed over, so it is the same message that goes once more, not another one with the same words. That one is
/// not a command either, and still says whose task it is.
#[tokio::test]
async fn an_order_that_reached_nobody_goes_once_more_as_the_same_message() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { start: Duration::from_millis(700), ..limits(|_, _| Some(9)) };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    a.slow.store(60_000, SeqCst);
    let mut want = start("one", "a");
    let Want::Start { words, .. } = &mut want else { panic!() };
    *words = "/share it".into();
    let one = boss.starts_with(&mut w, want).await;
    w.wait(300).await;
    a.slow.store(0, SeqCst);
    let mut p = programs.next().await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("not a message") };
    assert!(text.starts_with("The agent that started you gives you this.") && text.contains("/share it"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.words("w", "All of it.").await;
    p.end(key, Why::Done).await;
    rests(&mut w, &boss).await;
    let text = hears(&mut boss).await;
    assert!(text.contains("\"One\" is done, at the second try. It says:\n\nAll of it."), "{text}");
    assert_eq!((orders(&w, one), programs.none()), (vec![Sent::Taken], true));
}

mod helper_follow {
    use super::*;
    use nova_agents::{Agent, Later, Session, Start};
    use nova_host::{Options, Within};

    const A: &str = "Do one.";
    const B: &str = "Check the change.";
    const F: &str = "Check the phone too.";
    const AGAIN: &str = "Nova or your program was ended in the middle of this. \
        See what is done already, do nothing a second time, and go on.";

    async fn queue(w: &mut Window, boss: &Boss, helper: ThingId, words: &str, wait: bool) -> ItemId {
        let id = ItemId::new();
        let want = Want::Say {
            to: tools::short(helper.0),
            words: words.into(),
            when: tools::When::Next,
            wait,
            wake: false,
            take: false,
            model: None,
        };
        let at = w.got.len();
        w.send(Up::Get { id: 0, get: Get::Use(Use { proof: boss.p.proof.clone(), id: id.0, want }) });
        w.until("the follow-up in both talks", |w| {
            w.sent(id) == Some(Sent::Waiting) && sending(w, boss.thing, helper).1.id == id
        })
        .await;
        assert_eq!(sending(w, boss.thing, helper).1.waits, wait);
        if !wait {
            w.until("the acknowledgement", |w| w.got.len() > at || !w.no.is_empty()).await;
            let Some(Got::Used { text, .. }) = w.got.get(at) else { panic!("{:?}", w.no) };
            assert_eq!(text, &format!("Told {} \"One\".", tools::short(helper.0)));
        }
        assert_eq!(w.got.len(), at + usize::from(!wait));
        id
    }

    // Check both what went over the wire and which message was taken in that run.
    async fn take(w: &mut Window, p: &mut Program, helper: ThingId, id: ItemId, words: &str) -> String {
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("expected a new turn") };
        for order in [A, B, F, AGAIN] {
            assert_eq!(text.matches(order).count(), usize::from(order == words), "{text}");
        }
        p.tell(Event::Began(Some(key.clone()))).await;
        w.until("the order taken", |w| w.sent(id) == Some(Sent::Taken)).await;
        let item = w.all(helper).find(|it| it.id == id).unwrap();
        assert_eq!(item.run.unwrap().to_string(), key);
        let Body::Said(said) = &item.body else { panic!() };
        assert_eq!(said.text, words);
        assert_eq!(said.by, Who::Agent(w.thing(helper).from.unwrap()));
        key
    }

    async fn completed(w: &mut Window, boss: &mut Boss, helper: ThingId, answer: ItemId, result: &str) {
        let Tell::Steer { key, text, .. } = boss.p.hear().await else { panic!("expected the helper result") };
        let done = format!("{} \"One\" is done, at the second try. It says:\n\n{result}", tools::short(helper.0));
        assert_eq!(text.matches(&done).count(), 1, "{text}");
        boss.p.tell(Event::Steered { key, taken: true }).await;
        w.until("the result was taken", |w| orders(w, boss.thing) == [Sent::Taken; 2]).await;
        boss.ends().await;
        w.ended(boss.thing, 1).await;
        let answers = w
            .all(boss.thing)
            .filter_map(|it| match &it.body {
                Body::Said(said) if !said.answers.is_empty() => Some((said.text.as_str(), &said.answers)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(answers.len(), 1);
        let (words, replies) = answers[0];
        assert_eq!(words, done);
        assert_eq!(replies.len(), 1);
        assert_eq!((replies[0].to, replies[0].from, &replies[0].why), (answer, helper, &Some(Why::Done)));
        assert_eq!(orders(w, boss.thing), [Sent::Taken; 2]);
        assert!(w.no.is_empty(), "{:?}", w.no);
    }

    #[tokio::test]
    async fn a_follow_up_without_a_wait_crashes_in_its_own_turn() {
        let folder = tempfile::tempdir().unwrap();
        let (agent, mut programs) = Puppet::new("a", NONE);
        let _host = here(folder.path(), &[&agent], |_, _| Some(9));
        let mut w = Window::open(folder.path());
        let mut boss = Boss::new(&mut w, &mut programs).await;
        let helper = boss.starts(&mut w, "one", "a").await;
        let a = sending(&w, boss.thing, helper).1.id;
        let mut p = programs.next().await;
        let first = take(&mut w, &mut p, helper, a, A).await;
        let b = queue(&mut w, &boss, helper, B, false).await;
        p.end(first.clone(), Why::Done).await;
        let second = take(&mut w, &mut p, helper, b, B).await;
        assert_ne!(first, second);
        assert_eq!(w.ends(helper), [Why::Done]);
        let f = queue(&mut w, &boss, helper, F, false).await;
        let (before, _) = hops(&mut w, boss.thing, None).await;
        assert_eq!(before.iter().filter(|it| it.waits).map(|it| it.id).collect::<Vec<_>>(), [a]);
        assert_eq!(orders(&w, helper), [Sent::Taken, Sent::Taken, Sent::Waiting]);
        let at = w.got.len();
        drop(p);

        w.until("recovery or an early answer", |w| orders(w, helper).len() == 4 || orders(w, boss.thing).len() > 1)
            .await;
        assert_eq!(w.ends(helper), [Why::Done, Why::CutOff]);
        assert_eq!(orders(&w, helper).len(), 4, "{:?}", orders(&w, helper));
        let again = w.all(helper).find(|it| matches!(&it.body, Body::Said(s) if s.text == AGAIN)).unwrap().id;
        let mut retry = programs.next().await;
        assert!(retry.resume.is_some());
        // F already has its place in the queue, ahead of the new continuation.
        let key = take(&mut w, &mut retry, helper, f, F).await;
        retry.end(key, Why::Done).await;
        let key = take(&mut w, &mut retry, helper, again, AGAIN).await;
        assert_eq!(orders(&w, boss.thing), [Sent::Taken]);
        retry.words("w", "Both checked.").await;
        retry.end(key, Why::Done).await;
        retry.gone().await;
        w.ended(helper, 4).await;
        // A owns the outstanding call. Its reply points to the words produced by the continuation.
        completed(&mut w, &mut boss, helper, a, "Both checked.").await;
        let run = w.all(helper).find(|it| it.id == again).unwrap().run.unwrap();
        let last = w
            .all(helper)
            .find(|it| it.run == Some(run) && matches!(&it.body, Body::Words { text, .. } if text == "Both checked."))
            .unwrap();
        assert!(w.all(boss.thing).any(|it| {
            matches!(&it.body, Body::Said(s) if s.answers.iter().any(|r| r.to == a && r.last == Some(last.id) && r.line == "Both checked."))
        }));
        assert_eq!(w.ends(helper), [Why::Done, Why::CutOff, Why::Done, Why::Done]);
        assert_eq!(orders(&w, helper), [Sent::Taken; 4]);
        assert_eq!(w.all(helper).find(|it| it.id == b).unwrap().run.unwrap().to_string(), second);
        assert_eq!(w.got.len(), at);
        assert!(programs.none());
    }

    // Consume just the first Ready. The test controls when that program dies before claim.
    struct BeforeReady {
        puppet: Arc<Puppet>,
        first: AtomicBool,
    }

    impl Agent for BeforeReady {
        fn name(&self) -> &str {
            self.puppet.name()
        }

        fn look(&self) -> Later<'_, AgentInfo> {
            self.puppet.look()
        }

        fn holds(&self, rights: Rights) -> bool {
            self.puppet.holds(rights)
        }

        fn start(&self, start: Start) -> Later<'_, Session> {
            Box::pin(async move {
                let mut session = self.puppet.start(start).await;
                if self.first.swap(false, SeqCst) {
                    assert!(matches!(session.events.recv().await, Some(Event::Ready { .. })));
                }
                session
            })
        }
    }

    async fn startup(wait: bool) {
        let folder = tempfile::tempdir().unwrap();
        let (agent, mut bosses) = Puppet::new("a", NONE);
        let (puppet, mut programs) = Puppet::new("b", NONE);
        let options = Options {
            folder: folder.path().into(),
            name: "Here".into(),
            agents: vec![agent, Arc::new(BeforeReady { puppet, first: AtomicBool::new(true) })],
            limits: limits(|_, _| Some(9)),
            tools: Some(("nova".into(), vec!["mcp".into()])),
            outside: vec![],
            keys: None,
        };
        let _host = Within::new(options, None);
        let mut w = Window::open(folder.path());
        let mut boss = Boss::new(&mut w, &mut bosses).await;
        let helper = boss.starts(&mut w, "one", "b").await;
        let mut pending = programs.next().await;
        let a = sending(&w, boss.thing, helper).1.id;
        let at = w.got.len();
        let f = queue(&mut w, &boss, helper, F, wait).await;
        assert_eq!(orders(&w, helper), [Sent::Waiting; 2]);
        pending.tell(Event::Gone(Why::CutOff)).await;
        pending.gone().await;

        let mut retry = programs.next().await;
        let key = take(&mut w, &mut retry, helper, a, A).await;
        let failed = Why::Failed("b ended before it was ready.".into());
        assert_eq!(w.ends(helper), std::slice::from_ref(&failed));
        assert_eq!(w.sent(f), Some(Sent::Waiting), "the retry left the follow-up behind");
        retry.words("a", "Only the first check.").await;
        retry.end(key, Why::Done).await;
        let key = take(&mut w, &mut retry, helper, f, F).await;
        assert_eq!(w.ends(helper), [failed.clone(), Why::Done]);
        assert_eq!(orders(&w, boss.thing), [Sent::Taken]);
        assert_eq!(w.got.len(), at + usize::from(!wait), "answered before the follow-up ended");
        retry.words("f", "Phone checked.").await;
        retry.end(key, Why::Done).await;
        retry.gone().await;
        w.ended(helper, 3).await;
        if wait {
            w.until("the held result", |w| w.got.len() > at || !w.no.is_empty()).await;
            let Some(Got::Used { text, .. }) = w.got.get(at) else { panic!("{:?}", w.no) };
            let done = format!("{} \"One\" is done. It says:\n\nPhone checked.", tools::short(helper.0));
            let (_, body) = text.split_once('\n').unwrap();
            assert_eq!(body.rsplit_once('\n').unwrap().0, done);
        }
        completed(&mut w, &mut boss, helper, a, "Phone checked.").await;
        assert_eq!(w.got.len(), at + 1);
        let (all, _) = hops(&mut w, boss.thing, None).await;
        assert!(all.iter().all(|it| !it.waits));
        let follow = all.iter().filter(|it| it.answer && it.id == f).map(|it| it.line.as_str()).collect::<Vec<_>>();
        assert_eq!(follow, if wait { vec!["Phone checked."] } else { vec![] });
        assert_eq!(orders(&w, helper), [Sent::Taken; 2]);
        assert_eq!(w.ends(helper), [failed, Why::Done, Why::Done]);
        assert!(programs.none() && bosses.none());
    }

    #[tokio::test]
    async fn startup_crash_restores_a_follow_up_with_a_wait() {
        startup(true).await;
    }

    #[tokio::test]
    async fn startup_crash_restores_a_follow_up_without_a_wait() {
        startup(false).await;
    }

    async fn fresh_turn(w: &mut Window, programs: &mut Programs, helper: ThingId) {
        let before = w.ends(helper).len();
        let fresh = w.say(helper, "Only this new request.").await;
        let mut p = programs.next().await;
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("expected a fresh turn") };
        assert_eq!(text, "Only this new request.", "orders {:?}, notes {:?}", orders(w, helper), w.notes(helper));
        p.tell(Event::Began(Some(key.clone()))).await;
        w.until("the fresh request was taken", |w| w.sent(fresh) == Some(Sent::Taken)).await;
        p.end(key, Why::Done).await;
        p.gone().await;
        w.ended(helper, before + 1).await;
        assert!(programs.none());
    }

    async fn child_finishes(crash: bool, stop: bool) {
        let folder = tempfile::tempdir().unwrap();
        let (agent, mut programs) = Puppet::new("a", NONE);
        let _host = here(folder.path(), &[&agent], |_, _| Some(9));
        let mut w = Window::open(folder.path());
        let boss = Boss::new(&mut w, &mut programs).await;
        let helper = boss.starts(&mut w, "one", "a").await;
        let a = sending(&w, boss.thing, helper).1.id;
        let mut p = programs.next().await;
        let key = take(&mut w, &mut p, helper, a, A).await;
        let mut one = Boss { thing: helper, p, key };
        let child = one.starts(&mut w, "two", "a").await;
        let mut two = programs.next().await;
        let child_key = two.begin().await;
        w.until("the child took its order", |w| orders(w, child) == [Sent::Taken]).await;

        let b = queue(&mut w, &boss, helper, B, false).await;
        one.ends().await;
        let second = take(&mut w, &mut one.p, helper, b, B).await;
        assert_ne!(one.key, second);
        let f = if crash {
            let f = queue(&mut w, &boss, helper, F, false).await;
            drop(one);
            Some(f)
        } else {
            one.p.end(second, Why::Done).await;
            one.p.gone().await;
            None
        };
        w.until("only the child keeps the helper busy", |w| {
            w.ends(helper).len() == 2 && w.thing(helper).mark == Mark::Working { work: Work::Help }
        })
        .await;
        let end = if crash { Why::CutOff } else { Why::Done };
        assert_eq!(w.ends(helper), [Why::Done, end.clone()]);
        assert!(!w.thing(helper).waits && w.notes(helper).is_empty());
        let (before, _) = hops(&mut w, boss.thing, None).await;
        assert!(before.iter().any(|h| h.id == a && h.waits));
        assert!(sending(&w, helper, child).1.waits);
        if let Some(f) = f {
            assert_eq!(w.sent(f), Some(Sent::NotSent));
            assert_eq!(orders(&w, helper), [Sent::Taken, Sent::Taken, Sent::NotSent]);
        }
        if stop {
            w.ok(Act::Stop { thing: helper }).await;
            let (stopped, _) = hops(&mut w, boss.thing, None).await;
            assert_eq!(orders(&w, helper), [Sent::Taken, Sent::Taken, Sent::NotSent], "{:?}", w.notes(helper));
            assert!(stopped.iter().all(|h| !h.waits), "{stopped:?}");
            assert!(w.notes(helper).is_empty());
        }
        two.words("w", "The child counted seven.").await;
        two.end(child_key, Why::Done).await;
        two.gone().await;
        w.ended(child, 1).await;

        if stop {
            fresh_turn(&mut w, &mut programs, helper).await;
        } else {
            let mut next = programs.next().await;
            let Tell::Say { key, text, .. } = next.hear().await else { panic!("expected the child's result") };
            assert_eq!(text.matches("The child counted seven.").count(), 1, "{text}");
            assert!(!text.contains(F) && !text.contains(AGAIN), "{text}");
            next.tell(Event::Began(Some(key.clone()))).await;
            next.end(key, Why::Done).await;
            next.gone().await;
            w.ended(helper, 3).await;
        }
        let (after, _) = hops(&mut w, boss.thing, None).await;
        assert!(after.iter().all(|h| !h.waits), "{after:?}");
        assert_eq!(after.iter().filter(|h| h.answer && h.id == a).count(), 1);
        assert_eq!(after.iter().filter(|h| h.answer && h.from == child).count(), usize::from(!stop));
        assert_eq!(w.ends(helper), [Why::Done, end, Why::Done]);
        if let Some(f) = f {
            assert_eq!(w.sent(f), Some(Sent::NotSent));
            assert_eq!(orders(&w, helper), [Sent::Taken, Sent::Taken, Sent::NotSent, Sent::Taken]);
        } else {
            assert_eq!(orders(&w, helper), [Sent::Taken; 3]);
        }
        assert!(w.notes(helper).is_empty() && programs.none());
    }

    #[tokio::test]
    async fn stopping_while_waiting_for_a_child_cannot_restart_a_failed_follow_up() {
        child_finishes(true, true).await;
    }

    #[tokio::test]
    async fn a_childs_result_wakes_its_helper_once_after_a_crash_without_stop() {
        child_finishes(true, false).await;
    }

    #[tokio::test]
    async fn a_childs_result_wakes_its_helper_once_after_success() {
        child_finishes(false, false).await;
    }

    async fn child_during_stop(restart: bool, queued: bool) {
        const REPLY: &str = "The new request alone found thirteen.";
        const FRESH: &str = "Only the new request.";
        let folder = tempfile::tempdir().unwrap();
        let (agent, mut bosses) = Puppet::new("a", NONE);
        let (puppet, mut programs) = Puppet::new("b", NONE);
        let start_host = || here(folder.path(), &[&agent, &puppet], |_, _| Some(9));
        let host = start_host();
        let mut w = Window::open(folder.path());
        let mut boss = Boss::new(&mut w, &mut bosses).await;
        let helper = boss.starts(&mut w, "one", "b").await;
        let mut p = programs.next().await;
        let order = sending(&w, boss.thing, helper).1.id;
        let key = take(&mut w, &mut p, helper, order, A).await;
        let mut one = Boss { thing: helper, p, key };
        let child = one.starts(&mut w, "two", "b").await;
        let mut two = programs.next().await;
        let key = two.begin().await;
        w.until("the child took its order", |w| orders(w, child) == [Sent::Taken]).await;
        assert!(sending(&w, helper, child).1.waits);
        rests(&mut w, &boss).await;

        w.ok(Act::Stop { thing: helper }).await;
        assert!(matches!(one.p.hear().await, Tell::Stop));
        two.words("w", "The child counted seven.").await;
        two.end(key, Why::Done).await;
        two.gone().await;
        w.ended(child, 1).await;
        // The end is published before settlement. Read through the same lock before releasing the helper.
        hops(&mut w, boss.thing, None).await;
        assert_eq!(w.ends(child), [Why::Done]);
        assert!(w.ends(helper).is_empty());
        let fresh = if queued { Some(w.say(helper, FRESH).await) } else { None };

        let _host = if restart {
            drop(host);
            drop(w);
            let host = start_host();
            w = Window::open(folder.path());
            w.look_at(helper).await;
            host
        } else {
            one.p.end(one.key.clone(), Why::Stopped).await;
            w.until("the helper ended", |w| !w.ends(helper).is_empty()).await;
            host
        };
        assert_eq!(w.ends(helper), [Why::Stopped]);
        if let Some(id) = fresh {
            if restart {
                one.p = programs.next().await;
            }
            assert_eq!(hears(&mut one).await, FRESH);
            w.until("the fresh request was taken", |w| w.sent(id) == Some(Sent::Taken)).await;
            one.p.words("fresh", REPLY).await;
            one.ends().await;
            one.p.gone().await;
            w.ended(helper, 2).await;
            assert_eq!(w.words(helper), [REPLY]);
        } else {
            w.assert_closed(helper);
            one.p.gone().await;
            fresh_turn(&mut w, &mut programs, helper).await;
        }
        assert_eq!(w.ends(helper), [Why::Stopped, Why::Done]);
        assert!(programs.none());
        if restart {
            w.look_at(boss.thing).await;
            boss.p = bosses.next().await;
        }
        let text = hears(&mut boss).await;
        boss.ends().await;
        w.ended(boss.thing, 2).await;
        assert_eq!(orders(&w, boss.thing), [Sent::Taken; 2]);
        let report = format!("{} \"One\" was stopped by the person.", tools::short(helper.0));
        let expected = Answered { to: order, from: helper, why: Some(Why::Stopped), last: None, line: STOPPED.into() };
        let reply = only_reply(&w, boss.thing);
        assert_eq!(reply.answers, [expected], "{text}");
        for message in [text.as_str(), reply.text.as_str()] {
            assert!(!message.contains(REPLY) && !message.contains(FRESH) && !message.contains("is done"), "{message}");
            assert_eq!(message.matches(&report).count(), 1, "{message}");
        }
        assert!(!sending(&w, boss.thing, helper).1.waits);
        assert!(bosses.none());
    }

    #[tokio::test]
    async fn a_child_reply_during_stop_cannot_restart_the_helper() {
        child_during_stop(false, false).await;
    }

    #[tokio::test]
    async fn a_child_reply_during_stop_cannot_revive_the_helper_on_restart() {
        child_during_stop(true, false).await;
    }

    #[tokio::test]
    async fn only_fresh_input_survives_a_child_reply_during_stop() {
        child_during_stop(false, true).await;
    }

    #[tokio::test]
    async fn only_fresh_input_survives_a_child_reply_during_stop_and_restart() {
        child_during_stop(true, true).await;
    }

    fn only_reply(w: &Window, thing: ThingId) -> &Said {
        let mut replies = w.all(thing).filter_map(|it| match &it.body {
            Body::Said(said) if !said.answers.is_empty() => Some(said),
            _ => None,
        });
        let reply = replies.next().expect("the receiver recorded the answer");
        assert!(replies.next().is_none());
        reply
    }

    #[tokio::test]
    async fn without_stop_the_parent_hears_the_result_of_its_follow_up() {
        let folder = tempfile::tempdir().unwrap();
        let (agent, mut programs) = Puppet::new("a", NONE);
        let _host = here(folder.path(), &[&agent], |_, _| Some(9));
        let mut w = Window::open(folder.path());
        let mut boss = Boss::new(&mut w, &mut programs).await;
        let helper = boss.starts(&mut w, "one", "a").await;
        let order = sending(&w, boss.thing, helper).1.id;
        let mut p = programs.next().await;
        let key = take(&mut w, &mut p, helper, order, A).await;
        let follow = queue(&mut w, &boss, helper, B, false).await;
        rests(&mut w, &boss).await;
        p.end(key, Why::Done).await;
        let key = take(&mut w, &mut p, helper, follow, B).await;
        p.words("last", "The change works.").await;
        p.end(key, Why::Done).await;
        p.gone().await;
        w.ended(helper, 2).await;
        let text = hears(&mut boss).await;
        assert_eq!(text.matches("\"One\" is done. It says:\n\nThe change works.").count(), 1, "{text}");
        boss.ends().await;
        w.ended(boss.thing, 2).await;
        let (all, _) = hops(&mut w, boss.thing, None).await;
        assert_eq!(all.iter().filter(|h| h.answer).map(|h| h.id).collect::<Vec<_>>(), [order]);
        assert!(all.iter().all(|h| !h.waits));
    }

    async fn child_after_stop(restart: bool, fresh: bool) {
        const RESULT: &str = "The second count was eleven.";
        let folder = tempfile::tempdir().unwrap();
        let (agent, mut bosses) = Puppet::new("a", NONE);
        let (puppet, mut programs) = Puppet::new("b", NONE);
        let start_host = || here(folder.path(), &[&agent, &puppet], |_, _| Some(9));
        let host = start_host();
        let mut w = Window::open(folder.path());
        let boss = Boss::new(&mut w, &mut bosses).await;
        let helper = boss.starts(&mut w, "one", "b").await;
        let mut p = programs.next().await;
        let order = sending(&w, boss.thing, helper).1.id;
        let key = take(&mut w, &mut p, helper, order, A).await;
        let mut one = Boss { thing: helper, p, key };
        rests(&mut w, &boss).await;
        w.ok(Act::Stop { thing: helper }).await;
        assert!(matches!(one.p.hear().await, Tell::Stop));
        if fresh {
            let id = w.say(helper, "Count again.").await;
            let old = one.key.clone();
            one.p.end(old.clone(), Why::Stopped).await;
            assert_eq!(hears(&mut one).await, "Count again.");
            assert_ne!(one.key, old);
            w.until("the new turn took the request", |w| w.sent(id) == Some(Sent::Taken)).await;
            assert_eq!(w.ends(helper), [Why::Stopped]);
        }

        assert!(w.no.is_empty());
        let result = one.uses(&mut w, start("two", "b")).await;
        // If admitted, let the child settle before the stopped turn can acknowledge Stop.
        if result.starts_with("Started") {
            let child = |w: &Window| w.things.values().find(|t| t.from == Some(helper)).map(|t| t.id);
            w.until("the child exists", |w| child(w).is_some()).await;
            let child = child(&w).unwrap();
            w.look_at(child).await;
            let mut two = programs.next().await;
            let key = two.begin().await;
            w.until("the child took the order", |w| orders(w, child) == [Sent::Taken]).await;
            let sent = sending(&w, helper, child).1;
            assert!(sent.waits);
            if fresh {
                one.ends().await;
                one.p.gone().await;
                w.until("the fresh turn waits for the child", |w| {
                    w.ends(helper).len() == 2 && w.thing(helper).mark == Mark::Working { work: Work::Help }
                })
                .await;
            }
            two.words("count", RESULT).await;
            two.end(key, Why::Done).await;
            two.gone().await;
            w.ended(child, 1).await;
            hops(&mut w, boss.thing, None).await;
            if fresh {
                one.p = programs.next().await;
                let text = hears(&mut one).await;
                assert_eq!(text.matches(RESULT).count(), 1, "{text}");
                one.ends().await;
                one.p.gone().await;
                w.ended(helper, 3).await;
                let last = w.all(child).find(|it| matches!(it.body, Body::Words { .. })).unwrap().id;
                let answer =
                    Answered { to: sent.id, from: child, why: Some(Why::Done), last: Some(last), line: RESULT.into() };
                assert_eq!(only_reply(&w, helper).answers, [answer]);
                assert_eq!(w.ends(helper), [Why::Stopped, Why::Done, Why::Done]);
                assert_eq!(orders(&w, helper), [Sent::Taken; 3]);
                assert!(programs.none());
                return;
            }
        }
        assert!(!fresh, "{result}");
        let refused = w.no.len() == 1;
        assert!(w.ends(helper).is_empty());
        let _host = if restart {
            drop(host);
            drop(w);
            let host = start_host();
            w = Window::open(folder.path());
            w.look_at(helper).await;
            host
        } else {
            one.p.end(one.key.clone(), Why::Stopped).await;
            w.until("the stopped turn ended", |w| !w.ends(helper).is_empty()).await;
            host
        };
        assert_eq!(w.ends(helper), [Why::Stopped]);
        assert_eq!(orders(&w, helper), [Sent::Taken], "{result}");
        // A reconnect can supply the transcript before the list of sessions.
        w.until("the helper is listed after Stop", |w| w.things.contains_key(&helper)).await;
        w.ended(helper, 1).await;
        w.assert_closed(helper);
        one.p.gone().await;
        assert!(refused, "{result}");
        assert!(!w.things.values().any(|t| t.from == Some(helper)));
        assert!(programs.none());
    }

    #[tokio::test]
    async fn a_child_requested_after_stop_cannot_restart_the_helper() {
        child_after_stop(false, false).await;
    }

    #[tokio::test]
    async fn a_child_requested_after_stop_cannot_revive_the_helper_on_restart() {
        child_after_stop(true, false).await;
    }

    #[tokio::test]
    async fn a_fresh_turn_after_stop_can_still_start_a_child_and_hear_its_result() {
        child_after_stop(false, true).await;
    }

    async fn interrupted(stop: bool) {
        let folder = tempfile::tempdir().unwrap();
        let (agent, mut bosses) = Puppet::new("a", NONE);
        let (puppet, mut programs) = Puppet::new("b", NONE);
        let host = here(folder.path(), &[&agent, &puppet], |_, _| Some(9));
        let mut w = Window::open(folder.path());
        let boss = Boss::new(&mut w, &mut bosses).await;
        let helper = boss.starts(&mut w, "one", "b").await;
        let a = sending(&w, boss.thing, helper).1.id;
        let mut p = programs.next().await;
        take(&mut w, &mut p, helper, a, A).await;
        rests(&mut w, &boss).await;
        if stop {
            w.ok(Act::Stop { thing: helper }).await;
            assert!(matches!(p.hear().await, Tell::Stop));
            w.until("the host accepted Stop", |w| w.thing(helper).line == "Stopping").await;
        }
        assert!(w.ends(helper).is_empty() && sending(&w, boss.thing, helper).1.waits);
        // Keep the program alive without Ended until the host is gone.
        drop(host);
        drop(p);

        let note = "Its program ended in the middle, so Nova started it once more.";
        if !stop {
            let gated = Arc::new(BeforeReady { puppet: puppet.clone(), first: AtomicBool::new(true) });
            let options = Options {
                folder: folder.path().into(),
                name: "Here".into(),
                agents: vec![agent.clone(), gated],
                limits: limits(|_, _| Some(9)),
                tools: Some(("nova".into(), vec!["mcp".into()])),
                outside: vec![],
                keys: None,
            };
            let host = Within::new(options, None);
            let mut pending = programs.next().await;
            w.until("one continuation before Ready", |w| {
                w.starts.len() == 2 && orders(w, helper) == [Sent::Taken, Sent::Waiting]
            })
            .await;
            assert_eq!(w.ends(helper), [Why::CutOff]);
            assert_eq!(w.notes(helper), [note]);
            let retry = w.all(helper).find(|it| w.sent_of(it) == Some(Sent::Waiting)).unwrap().id;
            drop(host);
            pending.gone().await;

            let host = here(folder.path(), &[&agent, &puppet], |_, _| Some(9));
            let mut again = programs.next().await;
            take(&mut w, &mut again, helper, retry, AGAIN).await;
            assert_eq!(orders(&w, helper), [Sent::Taken; 2]);
            drop(host);
            drop(again);
        }

        drop(w);
        let _host = here(folder.path(), &[&agent, &puppet], |_, _| Some(9));
        let mut snapshot = Window::open(folder.path());
        snapshot.look_at(helper).await;
        snapshot.look_at(boss.thing).await;
        assert_eq!(snapshot.sent(a), Some(Sent::Taken));
        let ends = if stop { vec![Why::Stopped] } else { vec![Why::CutOff; 2] };
        assert_eq!(orders(&snapshot, helper), vec![Sent::Taken; ends.len()], "{:?}", snapshot.notes(helper));
        assert_eq!(snapshot.ends(helper), ends);
        assert!(!snapshot.busy(helper));
        assert!(!sending(&snapshot, boss.thing, helper).1.waits);
        assert_eq!(snapshot.notes(helper), if stop { vec![] } else { vec![note] });
        fresh_turn(&mut snapshot, &mut programs, helper).await;
        assert_eq!(orders(&snapshot, helper), vec![Sent::Taken; ends.len() + 1]);
    }

    #[tokio::test]
    async fn an_accepted_stop_survives_a_host_restart_before_ended() {
        interrupted(true).await;
    }

    #[tokio::test]
    async fn without_stop_the_same_continuation_survives_restart_and_is_tried_only_once() {
        interrupted(false).await;
    }
}

/// Hold one startup inside the poll that will return Ready. The test gets the program before the host does.
pub(super) fn gated(
    folder: &Path,
    agent: Arc<Puppet>,
) -> (nova_host::Within, impl FnOnce() -> std::sync::mpsc::Sender<()>) {
    use nova_agents::{Agent, Later, Session, Start};
    use nova_host::{Options, Within};
    use std::sync::{Mutex, mpsc};

    struct Gated {
        agent: Arc<Puppet>,
        next: Mutex<Option<mpsc::Receiver<()>>>,
    }

    impl Agent for Gated {
        fn name(&self) -> &str {
            self.agent.name()
        }

        fn look(&self) -> Later<'_, AgentInfo> {
            self.agent.look()
        }

        fn holds(&self, rights: Rights) -> bool {
            self.agent.holds(rights)
        }

        fn keeps_to_the_folder(&self) -> bool {
            self.agent.keeps_to_the_folder()
        }

        fn start(&self, start: Start) -> Later<'_, Session> {
            Box::pin(async move {
                let gate = self.next.lock().unwrap().take();
                let session = self.agent.start(start).await;
                if let Some(gate) = gate {
                    let result = tokio::task::block_in_place(|| gate.recv_timeout(LONG_ENOUGH));
                    assert_ne!(result, Err(mpsc::RecvTimeoutError::Timeout));
                }
                session
            })
        }
    }

    let gated = Arc::new(Gated { agent, next: Mutex::new(None) });
    let options = Options {
        folder: folder.into(),
        name: "Here".into(),
        agents: vec![gated.clone()],
        limits: limits(|_, _| Some(9)),
        tools: Some(("nova".into(), vec!["mcp".into()])),
        outside: vec![],
        keys: None,
    };
    (Within::new(options, None), move || {
        let (go, wait) = mpsc::channel();
        *gated.next.lock().unwrap() = Some(wait);
        go
    })
}

async fn stop_helper_start(after_failure: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let (_host, pause) = gated(folder.path(), a);
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let helper = boss.starts(&mut w, "one", "a").await;
    let mut first = programs.next().await;
    let key = first.begin().await;
    rests(&mut w, &boss).await;
    first.words("w", "First result").await;
    first.end(key, Why::Done).await;
    assert!(hears(&mut boss).await.contains("First result"));
    first.gone().await;
    w.ended(helper, 1).await;
    w.until("the boss took the first result", |w| orders(w, boss.thing) == [Sent::Taken; 2]).await;
    assert!(!sending(&w, boss.thing, helper).1.waits);

    if after_failure {
        // Nobody awaits this turn, so its broken connection cannot trigger a legitimate helper retry.
        let direct = w.say(helper, "Check once more").await;
        let mut p = programs.next().await;
        p.begin().await;
        w.until("the direct message was taken", |w| w.sent(direct) == Some(Sent::Taken)).await;
        let why = Why::Failed("connection lost".into());
        p.tell(Event::Gone(why.clone())).await;
        p.gone().await;
        w.ended(helper, 2).await;
        assert_eq!(w.ends(helper), [Why::Done, why]);
    }
    let ends = w.ends(helper);
    let notes = w.notes(helper).len();
    let go = pause();
    let item = ItemId::new();
    let want = Want::Say {
        to: tools::short(helper.0),
        words: "Check the new order".into(),
        when: tools::When::Next,
        wait: true,
        wake: false,
        take: false,
        model: None,
    };
    let at = w.got.len();
    w.send(Up::Get { id: 0, get: Get::Use(Use { proof: boss.p.proof.clone(), id: item.0, want }) });
    let mut pending = programs.next().await;
    w.until("the new order waits", |w| w.sent(item) == Some(Sent::Waiting) && w.busy(helper)).await;
    let asked = sending(&w, boss.thing, helper).1;
    assert_eq!((asked.id, asked.waits, w.thing(helper).waits), (item, true, false));

    w.ok(Act::Stop { thing: helper }).await;
    go.send(()).unwrap();
    assert_eq!(w.sent(item), Some(Sent::NotSent), "Stop requeued the new order");
    pending.gone().await;
    w.until("the answer to the held call", |w| w.got.len() > at || !w.no.is_empty()).await;
    let Some(Got::Used { text, .. }) = w.got.get(at) else { panic!("{:?}", w.no) };
    assert!(text.contains("stopped") || text.contains("cancelled"), "{text}");
    assert!(!text.contains("is done") && !text.contains("connection lost"), "{text}");
    boss.ends().await;
    w.ended(boss.thing, 2).await;
    assert_eq!(w.got.len(), at + 1);
    assert!(!sending(&w, boss.thing, helper).1.waits);
    assert_eq!(orders(&w, boss.thing), [Sent::Taken; 2], "no second answer as a message");
    assert_eq!(w.sent(item), Some(Sent::NotSent));
    assert_eq!(w.notes(helper).len(), notes);
    assert_eq!(w.ends(helper), ends);
    assert!(!w.busy(helper) && programs.none());
}

#[tokio::test]
async fn stopping_a_helper_before_claim_does_not_retry_an_old_failure() {
    stop_helper_start(true).await;
}

#[tokio::test]
async fn stopping_a_helper_before_claim_does_not_report_an_old_success() {
    stop_helper_start(false).await;
}

/// The helper's own helper keeps the first order open across an unrelated failed turn.
async fn stop_with_an_older_order(wait: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let (_host, pause) = gated(folder.path(), a);
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let helper = boss.starts(&mut w, "one", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let mut one = Boss { thing: helper, p, key };
    let child = one.starts(&mut w, "two", "a").await;
    let mut two = programs.next().await;
    two.begin().await;
    w.until("both orders taken", |w| orders(w, helper) == [Sent::Taken] && orders(w, child) == [Sent::Taken]).await;

    let direct = w.say(helper, "Check this for me").await;
    assert_eq!(w.sent(direct), Some(Sent::Waiting));
    one.ends().await;
    assert!(hears(&mut one).await.contains("Check this for me"));
    w.until("the direct message was taken", |w| w.sent(direct) == Some(Sent::Taken)).await;
    let why = Why::Failed("connection lost".into());
    one.p.tell(Event::Gone(why.clone())).await;
    one.p.gone().await;
    w.until("the helper still waits for its child", |w| {
        w.ends(helper).len() == 2 && w.thing(helper).mark == Mark::Working { work: Work::Help }
    })
    .await;
    assert_eq!(w.ends(helper), [Why::Done, why.clone()]);
    let first = sending(&w, boss.thing, helper).1;
    assert!(first.waits && sending(&w, helper, child).1.waits);
    let notes = w.notes(helper).len();

    let go = pause();
    let item = ItemId::new();
    let want = Want::Say {
        to: tools::short(helper.0),
        words: "Check the cancelled order".into(),
        when: tools::When::Next,
        wait,
        wake: false,
        take: false,
        model: None,
    };
    let at = w.got.len();
    w.send(Up::Get { id: 0, get: Get::Use(Use { proof: boss.p.proof.clone(), id: item.0, want }) });
    let mut pending = programs.next().await;
    w.until("the new order waits before claim", |w| {
        w.sent(item) == Some(Sent::Waiting) && sending(w, boss.thing, helper).1.id == item
    })
    .await;
    assert_eq!(sending(&w, boss.thing, helper).1.waits, wait);
    assert!(w.busy(helper) && !w.thing(helper).waits);
    if wait {
        assert_eq!(w.got.len(), at);
    } else {
        w.until("the acknowledgement", |w| w.got.len() > at || !w.no.is_empty()).await;
    }
    w.ok(Act::Stop { thing: helper }).await;
    let stopped = orders(&w, helper);
    w.until("the tool result", |w| w.got.len() > at || !w.no.is_empty()).await;
    let Some(Got::Used { text, .. }) = w.got.get(at) else { panic!("{:?}", w.no) };
    if wait {
        assert!(text.contains("stopped") || text.contains("cancelled"), "{text}");
        assert!(!text.contains("is done") && !text.contains("connection lost"), "{text}");
    } else {
        assert!(text.starts_with("Told "), "{text}");
    }
    let reply = text.clone();

    // Give the worker a real next message so even the passing case has a Say to inspect.
    let fresh = w.say(helper, "Only this after Stop").await;
    go.send(()).unwrap();
    w.until("the next claim", |w| orders(w, helper).contains(&Sent::Starting)).await;
    if pending.is_gone() {
        pending.gone().await;
        pending = programs.next().await;
    }
    let Tell::Say { key, text, .. } = pending.hear().await else { panic!("expected the next message") };
    assert_eq!(
        stopped,
        [Sent::Taken, Sent::Taken, Sent::NotSent],
        "tool result: {reply}, next Say: {text}, notes: {:?}",
        w.notes(helper)
    );
    assert_eq!(w.sent(fresh), Some(Sent::Starting), "{text}");
    assert!(text.contains("Only this after Stop") && !text.contains("Check the cancelled order"), "{text}");
    pending.tell(Event::Began(Some(key.clone()))).await;
    pending.end(key, Why::Done).await;
    pending.gone().await;
    w.ended(helper, 3).await;
    assert_eq!(w.ends(helper), [Why::Done, why, Why::Done]);
    assert_eq!(w.sent(item), Some(Sent::NotSent));
    assert_eq!(w.sent(fresh), Some(Sent::Taken));
    assert_eq!(w.notes(helper).len(), notes);
    assert_eq!(w.got.len(), at + 1);
    assert!(!sending(&w, boss.thing, helper).1.waits);
    let answers = w.all(boss.thing).filter_map(|it| match &it.body {
        Body::Said(said) => Some(&said.answers),
        _ => None,
    });
    assert_eq!(answers.flatten().map(|a| a.to).collect::<Vec<_>>(), [first.id]);
    assert!(programs.none());
}

#[tokio::test]
async fn an_older_order_cannot_revive_a_stopped_order_that_waits() {
    stop_with_an_older_order(true).await;
}

#[tokio::test]
async fn an_older_order_cannot_revive_a_stopped_order_without_a_wait() {
    stop_with_an_older_order(false).await;
}

mod helper_owner {
    use super::*;

    const QUESTION: &str = "Check the blue receipt.";
    const NOTE: &str = "Its program ended in the middle, so Nova started it once more.";
    const AGAIN: &str = "Nova or your program was ended in the middle of this. \
        See what is done already, do nothing a second time, and go on.";

    fn ask(w: &Window, boss: &Boss, helper: ThingId, when: tools::When) -> (ItemId, usize) {
        let item = ItemId::new();
        let want = Want::Say {
            to: tools::short(helper.0),
            words: QUESTION.into(),
            when,
            wait: true,
            wake: false,
            take: false,
            model: None,
        };
        let at = w.got.len();
        w.send(Up::Get { id: 0, get: Get::Use(Use { proof: boss.p.proof.clone(), id: item.0, want }) });
        (item, at)
    }

    async fn reply(w: &mut Window, at: usize) -> String {
        w.until("the result of the held call", |w| w.got.len() > at || !w.no.is_empty()).await;
        let Some(Got::Used { text, .. }) = w.got.get(at) else { panic!("{:?}", w.no) };
        text.clone()
    }

    async fn queued(w: &mut Window, helper: ThingId) -> ItemId {
        w.until("the continuation before Ready", |w| {
            orders(w, helper) == [Sent::Taken, Sent::Taken, Sent::Waiting] && w.busy(helper) && !w.thing(helper).waits
        })
        .await;
        assert_eq!(w.notes(helper), [NOTE]);
        let retry = w.all(helper).find(|it| w.sent_of(it) == Some(Sent::Waiting)).unwrap();
        assert_eq!(retry.run, None);
        assert!(matches!(&retry.body, Body::Said(said) if said.text == AGAIN));
        retry.id
    }

    async fn two_waits(stop: bool) {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let (_host, pause) = gated(folder.path(), a);
        let mut w = Window::open(folder.path());
        let mut boss = Boss::new(&mut w, &mut programs).await;
        let helper = boss.starts(&mut w, "one", "a").await;
        let mut p = programs.next().await;
        let run = p.begin().await;
        w.until("the original order was taken", |w| orders(w, helper) == [Sent::Taken]).await;
        let first = sending(&w, boss.thing, helper).1.id;

        let (second, at) = ask(&w, &boss, helper, tools::When::Now);
        let Tell::Steer { key, text, .. } = p.hear().await else { panic!("expected a steer") };
        assert_eq!(key, second.to_string());
        assert!(text.contains(QUESTION), "{text}");
        p.tell(Event::Steered { key, taken: true }).await;
        w.until("both messages were taken", |w| orders(w, helper) == [Sent::Taken; 2]).await;
        for id in [first, second] {
            let item = w.all(helper).find(|it| it.id == id).unwrap();
            assert_eq!(item.run.unwrap().to_string(), run);
        }

        // Release the call before the crash so neither wait depends on a held caller.
        rests(&mut w, &boss).await;
        let later = reply(&mut w, at).await;
        assert!(later.contains("its answer comes as your next message"), "{later}");
        let (before, older) = hops(&mut w, boss.thing, None).await;
        assert!(!older && before.len() == 2, "{before:?}");
        for id in [first, second] {
            assert!(before.iter().any(|h| h.id == id && !h.answer && h.waits && h.sent == Sent::Taken), "{before:?}");
        }
        let go = pause();
        drop(p);
        let mut pending = programs.next().await;
        let retry = queued(&mut w, helper).await;
        assert_eq!(w.ends(helper), [Why::CutOff]);

        let (next, expected, states) = if stop {
            w.ok(Act::Stop { thing: helper }).await;
            w.until("Stop withdrew the continuation", |w| w.sent(retry) == Some(Sent::NotSent)).await;
            let fresh = w.say(helper, "Only the green receipt.").await;
            (fresh, "Only the green receipt.", vec![Sent::Taken, Sent::Taken, Sent::NotSent, Sent::Taken])
        } else {
            (retry, AGAIN, vec![Sent::Taken; 3])
        };
        go.send(()).unwrap();
        w.until("the next claim", |w| orders(w, helper).contains(&Sent::Starting)).await;
        if pending.is_gone() {
            pending.gone().await;
            pending = programs.next().await;
        }
        let Tell::Say { key, text, .. } = pending.hear().await else { panic!("expected the next Say") };
        assert_eq!(text, expected, "orders {:?}, notes {:?}", orders(&w, helper), w.notes(helper));
        assert_eq!(w.sent(next), Some(Sent::Starting));
        pending.tell(Event::Began(Some(key.clone()))).await;
        pending.words("w", "Checked the receipt.").await;
        pending.end(key, Why::Done).await;
        pending.gone().await;
        w.ended(helper, 2).await;
        assert_eq!(w.ends(helper), [Why::CutOff, Why::Done]);
        assert_eq!(orders(&w, helper), states);
        assert_eq!(w.notes(helper), [NOTE]);

        let answer = hears(&mut boss).await;
        if stop {
            assert!(answer.contains("stopped") && !answer.contains("Checked the receipt."), "{answer}");
        } else {
            assert!(answer.contains("Checked the receipt."), "{answer}");
        }
        boss.ends().await;
        w.ended(boss.thing, 2).await;
        assert_eq!(w.got.len(), at + 2, "one call result and one history query");
        let (after, older) = hops(&mut w, boss.thing, None).await;
        assert!(!older && after.iter().all(|h| !h.waits), "{after:?}");
        assert_eq!(orders(&w, boss.thing), [Sent::Taken; 2]);
        assert!(programs.none());
    }

    #[tokio::test]
    async fn stopping_the_continuation_cannot_retry_the_same_crash_through_the_other_wait() {
        two_waits(true).await;
    }

    #[tokio::test]
    async fn two_waits_on_one_crash_run_one_continuation() {
        two_waits(false).await;
    }

    async fn held_answer(crash: bool) {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let (_host, pause) = gated(folder.path(), a);
        let mut w = Window::open(folder.path());
        let mut boss = Boss::new(&mut w, &mut programs).await;
        let helper = boss.starts(&mut w, "one", "a").await;
        let mut first = programs.next().await;
        let key = first.begin().await;
        rests(&mut w, &boss).await;
        first.words("w", "First result.").await;
        first.end(key, Why::Done).await;
        assert!(hears(&mut boss).await.contains("First result."));
        first.gone().await;
        w.ended(helper, 1).await;
        w.until("the boss took the first result", |w| orders(w, boss.thing) == [Sent::Taken; 2]).await;
        assert!(!sending(&w, boss.thing, helper).1.waits);

        let (item, at) = ask(&w, &boss, helper, tools::When::Next);
        let mut p = programs.next().await;
        let Tell::Say { mut key, text, .. } = p.hear().await else { panic!("expected the question") };
        assert!(text.contains(QUESTION), "{text}");
        p.tell(Event::Began(Some(key.clone()))).await;
        w.until("the new question was taken", |w| w.sent(item) == Some(Sent::Taken)).await;
        let asked = sending(&w, boss.thing, helper).1;
        assert_eq!((asked.id, asked.waits, w.got.len()), (item, true, at));

        if crash {
            let go = pause();
            drop(p);
            p = programs.next().await;
            let retry = queued(&mut w, helper).await;
            assert_eq!(w.ends(helper), [Why::Done, Why::CutOff]);
            go.send(()).unwrap();
            let Tell::Say { key: resumed, text, .. } = p.hear().await else { panic!("expected the continuation") };
            assert_eq!(text, AGAIN);
            key = resumed;
            p.tell(Event::Began(Some(key.clone()))).await;
            w.until("the continuation was taken", |w| w.sent(retry) == Some(Sent::Taken)).await;
        }
        const RESULT: &str = "The receipt totals 317.";
        p.words("w", RESULT).await;
        p.end(key, Why::Done).await;
        p.gone().await;
        let ends = if crash { vec![Why::Done, Why::CutOff, Why::Done] } else { vec![Why::Done; 2] };
        w.ended(helper, ends.len()).await;
        assert_eq!(w.ends(helper), ends);
        assert_eq!(orders(&w, helper), vec![Sent::Taken; ends.len()]);
        assert_eq!(w.notes(helper), if crash { vec![NOTE] } else { vec![] });

        let call = reply(&mut w, at).await;
        assert!(!call.contains("stopped") && !call.contains("cancelled"), "{call}");
        let later = call.contains("its answer comes as your next message");
        boss.ends().await;
        let mut answer = call;
        if later {
            assert!(crash && !answer.contains(RESULT), "{answer}");
            answer = hears(&mut boss).await;
            boss.ends().await;
        }
        assert_eq!(answer.matches(RESULT).count(), 1, "{answer}");
        assert!(!answer.contains("stopped") && !answer.contains("cancelled"), "{answer}");
        let turns = if later { 3 } else { 2 };
        w.ended(boss.thing, turns).await;
        assert_eq!(orders(&w, boss.thing), vec![Sent::Taken; turns]);
        assert_eq!(w.got.len(), at + 1);
        assert!(!sending(&w, boss.thing, helper).1.waits);
        let (after, older) = hops(&mut w, boss.thing, None).await;
        assert!(!older && after.iter().all(|h| !h.waits), "{after:?}");
        assert!(programs.none());
    }

    #[tokio::test]
    async fn a_held_question_gets_one_real_answer_after_its_continuation() {
        held_answer(true).await;
    }

    #[tokio::test]
    async fn an_uninterrupted_question_is_answered_once_in_the_call() {
        held_answer(false).await;
    }

    mod answers {
        use super::*;

        const BLUE: &str = "Blue totals 317.";
        const GREEN: &str = "Green totals 986.";

        async fn start_one(w: &mut Window, programs: &mut Programs) -> (Boss, ThingId, Program, ItemId) {
            let boss = Boss::new(w, programs).await;
            let helper = boss.starts(w, "one", "a").await;
            let first = sending(w, boss.thing, helper).1.id;
            let mut p = programs.next().await;
            let key = p.begin().await;
            w.until("the first order was taken", |w| w.sent(first) == Some(Sent::Taken)).await;
            assert_eq!(w.all(helper).find(|it| it.id == first).unwrap().run.unwrap().to_string(), key);
            (boss, helper, p, first)
        }

        async fn steer(w: &mut Window, p: &mut Program, id: ItemId, taken: Option<bool>) {
            let Tell::Steer { key, text, .. } = p.hear().await else { panic!("expected a steer") };
            assert_eq!(key, id.to_string());
            assert!(text.contains(QUESTION), "{text}");
            w.until("the steer was dispatched", |w| w.sent(id) == Some(Sent::Starting)).await;
            if let Some(taken) = taken {
                p.tell(Event::Steered { key, taken }).await;
                let sent = if taken { Sent::Taken } else { Sent::Waiting };
                w.until("the steering receipt", |w| w.sent(id) == Some(sent)).await;
            }
        }

        async fn recovery(w: &mut Window, programs: &mut Programs, helper: ThingId, second: Sent) -> (Program, ItemId) {
            let p = programs.next().await;
            w.until("the continuation before Ready", |w| orders(w, helper).len() >= 3).await;
            assert_eq!(w.ends(helper), [Why::CutOff]);
            assert_eq!(orders(w, helper), [Sent::Taken, second, Sent::Waiting]);
            assert_eq!(w.notes(helper), [NOTE]);
            let retry = w.all(helper).find(|it| matches!(&it.body, Body::Said(s) if s.text == AGAIN)).unwrap();
            assert_eq!(retry.run, None);
            (p, retry.id)
        }

        async fn finish(
            w: &mut Window,
            p: &mut Program,
            helper: ThingId,
            id: ItemId,
            prompt: &str,
            words: &str,
        ) -> ItemId {
            let Tell::Say { key, text, .. } = p.hear().await else { panic!("expected a new turn") };
            for order in [QUESTION, AGAIN, "Do one."] {
                assert_eq!(text.matches(order).count(), usize::from(order == prompt), "{text}");
            }
            p.tell(Event::Began(Some(key.clone()))).await;
            w.until("the right order was taken", |w| w.sent(id) == Some(Sent::Taken)).await;
            let run = w.all(helper).find(|it| it.id == id).unwrap().run.unwrap();
            assert_eq!(run.to_string(), key);
            p.words(&key, words).await;
            p.end(key, Why::Done).await;
            w.until("the words in that run", |w| w.words(helper).contains(&words)).await;
            w.all(helper)
                .find(|it| it.run == Some(run) && matches!(&it.body, Body::Words { text, .. } if text == words))
                .unwrap()
                .id
        }

        fn answer(w: &Window, who: ThingId, id: ItemId) -> &Answered {
            let mut replies = w
                .all(who)
                .flat_map(|it| match &it.body {
                    Body::Said(said) => said.answers.as_slice(),
                    _ => &[],
                })
                .filter(|a| a.to == id);
            let found = replies.next().unwrap();
            assert!(replies.next().is_none());
            found
        }

        fn green(w: &Window, boss: &Boss, helper: ThingId, first: ItemId, last: ItemId) {
            assert_eq!(
                answer(w, boss.thing, first),
                &Answered { to: first, from: helper, why: Some(Why::Done), last: Some(last), line: GREEN.into() }
            );
        }

        // Release the call so both answers arrive in the same message. Only a receipt links both to the retry.
        async fn shared(receipt: Option<bool>) {
            let folder = tempfile::tempdir().unwrap();
            let (a, mut programs) = Puppet::new("a", NONE);
            let (_host, pause) = gated(folder.path(), a);
            let mut w = Window::open(folder.path());
            let (mut boss, helper, mut p, first) = start_one(&mut w, &mut programs).await;
            let (second, at) = ask(&w, &boss, helper, tools::When::Now);
            steer(&mut w, &mut p, second, receipt).await;
            rests(&mut w, &boss).await;
            let later = reply(&mut w, at).await;
            assert!(later.contains("its answer comes as your next message"), "{later}");
            let go = pause();
            drop(p);
            let state = match receipt {
                Some(true) => Sent::Taken,
                Some(false) => Sent::Waiting,
                None => Sent::Unsure,
            };
            let (mut p, retry) = recovery(&mut w, &mut programs, helper, state).await;
            let run = |id| w.all(helper).find(|it| it.id == id).unwrap().run.unwrap();
            if state != Sent::Waiting {
                assert_eq!(run(first), run(second));
            }
            go.send(()).unwrap();
            let blue = if state == Sent::Waiting {
                Some(finish(&mut w, &mut p, helper, second, QUESTION, BLUE).await)
            } else {
                None
            };
            let last = finish(&mut w, &mut p, helper, retry, AGAIN, GREEN).await;
            p.gone().await;
            w.ended(helper, 2 + usize::from(blue.is_some())).await;
            let final_state = if blue.is_some() { Sent::Taken } else { state };
            assert_eq!(orders(&w, helper), [Sent::Taken, final_state, Sent::Taken]);
            let text = hears(&mut boss).await;
            boss.ends().await;
            w.ended(boss.thing, 2).await;
            green(&w, &boss, helper, first, last);
            let name = format!("{} \"One\" ", tools::short(helper.0));
            let done = format!("{name}is done, at the second try. It says:\n\n{GREEN}");
            let count = 1 + usize::from(state == Sent::Taken);
            assert_eq!(text.matches(&done).count(), count, "{text}");
            assert_eq!(text.matches(GREEN).count(), count, "{text}");
            assert_eq!(text.matches(" is done").count(), 1 + usize::from(receipt.is_some()), "{text}");
            if let Some(blue) = blue {
                let other = answer(&w, boss.thing, second);
                assert_eq!(
                    (other.from, other.last, &other.why, other.line.as_str()),
                    (helper, Some(blue), &Some(Why::Done), BLUE)
                );
                assert_eq!(text.matches(&format!("{name}is done. It says:\n\n{BLUE}")).count(), 1, "{text}");
            } else if state == Sent::Taken {
                green(&w, &boss, helper, second, last);
            } else {
                let other = answer(&w, boss.thing, second);
                assert_eq!((other.from, other.last), (helper, None));
                assert_ne!(other.why, Some(Why::Done));
                assert_eq!(text.matches("not confirmed").count(), 1, "{text}");
                assert!(!text.contains("It said nothing"), "{text}");
            }
            assert_eq!(orders(&w, boss.thing), [Sent::Taken; 2]);
            assert_eq!(w.got.len(), at + 1);
            assert!(hops(&mut w, boss.thing, None).await.0.iter().all(|h| !h.waits));
            assert!(programs.none());
        }

        #[tokio::test]
        async fn an_unanswered_steer_cannot_inherit_the_first_orders_success() {
            shared(None).await;
        }

        #[tokio::test]
        async fn a_taken_steer_shares_the_first_orders_continuation() {
            shared(Some(true)).await;
        }

        #[tokio::test]
        async fn releasing_a_declined_steer_keeps_its_answer_separate() {
            shared(Some(false)).await;
        }

        // B has its own turn before the continuation of A. The held call and its history must agree.
        async fn independent(when: tools::When) {
            let folder = tempfile::tempdir().unwrap();
            let (a, mut programs) = Puppet::new("a", NONE);
            let (_host, pause) = gated(folder.path(), a);
            let mut w = Window::open(folder.path());
            let (mut boss, helper, mut p, first) = start_one(&mut w, &mut programs).await;
            let (second, at) = ask(&w, &boss, helper, when);
            if when == tools::When::Now {
                steer(&mut w, &mut p, second, Some(false)).await;
            } else {
                w.until("the queued question", |w| w.sent(second) == Some(Sent::Waiting)).await;
            }
            assert_eq!(orders(&w, helper), [Sent::Taken, Sent::Waiting]);
            assert_eq!(w.got.len(), at);
            let go = pause();
            drop(p);
            let (mut p, retry) = recovery(&mut w, &mut programs, helper, Sent::Waiting).await;
            go.send(()).unwrap();
            let blue = finish(&mut w, &mut p, helper, second, QUESTION, BLUE).await;
            let last = finish(&mut w, &mut p, helper, retry, AGAIN, GREEN).await;
            p.gone().await;
            w.ended(helper, 3).await;
            assert_eq!(w.ends(helper), [Why::CutOff, Why::Done, Why::Done]);
            assert_eq!(orders(&w, helper), [Sent::Taken; 3]);

            let call = reply(&mut w, at).await;
            let Tell::Steer { key, text, .. } = boss.p.hear().await else { panic!("expected the parent's result") };
            assert!(
                text.contains("is done, at the second try") && text.contains(GREEN) && !text.contains(BLUE),
                "{text}"
            );
            boss.p.tell(Event::Steered { key, taken: true }).await;
            w.until("the parent took the result", |w| orders(w, boss.thing) == [Sent::Taken; 2]).await;
            boss.ends().await;
            w.ended(boss.thing, 1).await;
            green(&w, &boss, helper, first, last);
            assert_eq!(w.got.len(), at + 1);
            let (all, older) = hops(&mut w, boss.thing, None).await;
            assert!(!older && all.iter().all(|h| !h.waits), "{all:?}");
            let history = all
                .iter()
                .filter(|h| h.answer && h.id == second)
                .map(|h| (h.item, h.line.as_str()))
                .collect::<Vec<_>>();
            assert_eq!(history, [(Some(blue), BLUE)], "{call}");
            assert_eq!(call.matches(&format!("is done. It says:\n\n{BLUE}")).count(), 1, "{call}");
            assert!(!call.contains(GREEN) && !call.contains("second try"), "{call}");
            assert!(programs.none());
        }

        #[tokio::test]
        async fn a_declined_steer_keeps_its_own_answer_after_the_crash() {
            independent(tools::When::Now).await;
        }

        #[tokio::test]
        async fn a_queued_question_keeps_its_own_answer_before_the_continuation() {
            independent(tools::When::Next).await;
        }

        async fn other_caller(when: tools::When, defer: bool) {
            let folder = tempfile::tempdir().unwrap();
            let (a, mut programs) = Puppet::new("a", NONE);
            let (_host, pause) = gated(folder.path(), a);
            let mut w = Window::open(folder.path());
            let (mut boss, helper, mut p, first) = start_one(&mut w, &mut programs).await;
            let thing = ThingId::new();
            let workspace = w.thing(helper).workspace;
            let kind = Kind::Thread { pick: Some(pick_of("a")) };
            w.ok(Act::Make { id: thing, workspace, kind, name: None }).await;
            w.look_at(thing).await;
            w.say(thing, "Ask for a receipt.").await;
            let mut other = programs.next().await;
            let key = other.begin().await;
            let mut caller = Boss { thing, p: other, key };
            let (second, at) = ask(&w, &caller, helper, when);
            let state = if when == tools::When::Now {
                steer(&mut w, &mut p, second, Some(true)).await;
                p.words("partial", "Only a partial count.").await;
                w.until("the partial count", |w| w.words(helper) == ["Only a partial count."]).await;
                Sent::Taken
            } else {
                w.until("the other caller's question", |w| w.sent(second) == Some(Sent::Waiting)).await;
                Sent::NotSent
            };
            w.until("the caller waits for that item", |w| {
                w.all(thing).any(
                    |it| matches!(&it.body, Body::Did(d) if d.said.as_ref().is_some_and(|s| s.id == second && s.waits)),
                )
            })
            .await;
            rests(&mut w, &boss).await;
            if defer {
                rests(&mut w, &caller).await;
                let later = reply(&mut w, at).await;
                assert!(later.contains("its answer comes as your next message"), "{later}");
            }
            let go = pause();
            drop(p);
            let (mut p, retry) = recovery(&mut w, &mut programs, helper, state).await;
            assert_eq!(w.all(helper).find(|it| it.id == second).unwrap().run.is_some(), state == Sent::Taken);
            go.send(()).unwrap();
            let last = finish(&mut w, &mut p, helper, retry, AGAIN, GREEN).await;
            p.gone().await;
            w.ended(helper, 2).await;
            assert_eq!(orders(&w, helper), [Sent::Taken, state, Sent::Taken]);
            let parent = hears(&mut boss).await;
            assert_eq!(parent.matches(GREEN).count(), 1, "{parent}");
            boss.ends().await;
            w.ended(boss.thing, 2).await;
            green(&w, &boss, helper, first, last);
            let text = if defer { hears(&mut caller).await } else { reply(&mut w, at).await };
            caller.ends().await;
            let turns = 1 + usize::from(defer);
            w.ended(thing, turns).await;
            assert_eq!(orders(&w, thing), vec![Sent::Taken; turns]);
            assert_eq!(w.got.len(), at + 1);
            if state == Sent::Taken {
                green(&w, &caller, helper, second, last);
                assert_eq!(text.matches(GREEN).count(), 1, "{text}");
                assert!(!text.contains("Only a partial count."), "{text}");
            } else if defer {
                let other = answer(&w, thing, second);
                assert_eq!((other.from, other.last, &other.why), (helper, None, &None));
            }
            let (all, older) = hops(&mut w, thing, None).await;
            assert!(!older && all.iter().all(|h| !h.waits), "{all:?}");
            let expected = (state == Sent::Taken).then_some(last);
            assert_eq!(
                all.iter().filter(|h| h.answer && h.id == second).map(|h| h.item).collect::<Vec<_>>(),
                [expected]
            );
            if state == Sent::NotSent {
                assert!(
                    !text.contains("is done") && !text.contains("It said nothing") && !text.contains(GREEN),
                    "{text}"
                );
                assert_eq!(text.matches("not sent").count(), 1, "{text}");
            }
            assert!(programs.none());
        }

        #[tokio::test]
        async fn another_callers_unsent_question_gets_no_success_in_the_call() {
            other_caller(tools::When::Next, false).await;
        }

        #[tokio::test]
        async fn another_callers_unsent_question_gets_no_success_in_the_next_message() {
            other_caller(tools::When::Next, true).await;
        }

        #[tokio::test]
        async fn another_callers_taken_steer_shares_the_result_and_its_history() {
            other_caller(tools::When::Now, true).await;
        }
    }
}

async fn hops(w: &mut Window, thing: ThingId, before: Option<u64>) -> (Vec<Hop>, bool) {
    let at = w.got.len();
    w.send(Up::Get { id: 0, get: Get::Hops { thing, before } });
    w.until("what they said to each other", |w| w.got.len() > at || !w.no.is_empty()).await;
    let Some(Got::Hops { hops, older }) = w.got.get(at) else { panic!("{:?}", w.no) };
    (hops.clone(), *older)
}

/// The sending, where it stands in the talk of the one that sent it.
fn sending(w: &Window, thing: ThingId, to: ThingId) -> (ItemId, Sending) {
    let of = |it: &Item| {
        if let Body::Did(did) = &it.body {
            did.said.clone().filter(|_| did.thing == Some(to)).map(|said| (it.id, said))
        } else {
            None
        }
    };
    w.all(thing).filter_map(of).last().expect("it says what it sent")
}

/// Who looks at the work of many sees each message once: where it was said, how far it came, and what answered it.
#[tokio::test]
async fn what_they_said_to_each_other_is_one_list_and_each_answer_knows_its_message() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "one", "a").await;
    let mut p1 = programs.next().await;
    let (_, k1) = does(&mut p1).await;
    let two = boss.starts(&mut w, "two", "a").await;
    let mut p2 = programs.next().await;
    let (_, k2) = does(&mut p2).await;
    // Their programs have said that they began. The engine hears it a moment later.
    w.until("both have taken it", |w| [one, two].iter().all(|it| orders(w, *it) == [Sent::Taken])).await;

    let ((at1, said1), (at2, said2)) = (sending(&w, boss.thing, one), sending(&w, boss.thing, two));
    assert!(said1.waits && said1.line.contains("one") && !said1.line.contains('\n'), "{said1:?}");
    let there = w.all(one).find(|it| it.id == said1.id).expect("the other talk has all of it, under the same id");
    assert!(matches!(&there.body, Body::Said(said) if said.by == Who::Agent(boss.thing)));
    let (all, older) = hops(&mut w, boss.thing, None).await;
    let short = |it: &Hop| (it.id, it.answer, it.from, it.to, it.sent, it.waits, it.item);
    assert_eq!(
        all.iter().map(short).collect::<Vec<_>>(),
        [
            (said2.id, false, boss.thing, two, Sent::Taken, true, Some(at2)),
            (said1.id, false, boss.thing, one, Sent::Taken, true, Some(at1)),
        ]
    );
    assert_eq!((&all[1].line, older), (&said1.line, false));

    rests(&mut w, &boss).await;
    p1.words("w", "The till is right.\nMore of it.").await;
    p1.end(k1, Why::Done).await;
    p2.end(k2, Why::Failed("The tests are red.".into())).await;
    hears(&mut boss).await;
    w.until("both answers", |w| {
        w.all(boss.thing).any(|it| matches!(&it.body, Body::Said(said) if said.answers.len() == 2))
    })
    .await;
    let answers = w
        .all(boss.thing)
        .find_map(|it| {
            if let Body::Said(said) = &it.body { Some(said.answers.clone()).filter(|it| !it.is_empty()) } else { None }
        })
        .unwrap();
    let words = w.all(one).find(|it| matches!(it.body, Body::Words { .. })).unwrap().id;
    assert_eq!(
        answers[0],
        Answered {
            to: said1.id,
            from: one,
            last: Some(words),
            why: Some(Why::Done),
            line: "The till is right.".into()
        }
    );
    assert_eq!((answers[1].to, answers[1].from, answers[1].last), (said2.id, two, None));
    assert!(matches!(answers[1].why, Some(Why::Failed(_))));

    // A question into a call is answered into that call, and the list has the answer all the same.
    let ask = Want::Say {
        to: tools::short(one.0),
        words: "Is it round?".into(),
        take: false,
        model: None,
        when: tools::When::Next,
        wait: true,
        wake: false,
    };
    let at = w.got.len();
    w.send(Up::Get { id: 0, get: Get::Use(Use { proof: boss.p.proof.clone(), id: uuid::Uuid::now_v7(), want: ask }) });
    let mut p1 = programs.next().await;
    p1.answer("It is round.").await;
    w.until("the answer", |w| w.got.len() > at).await;
    let (all, _) = hops(&mut w, boss.thing, None).await;
    let asked = sending(&w, boss.thing, one);
    assert!(
        !asked.1.waits && !sending(&w, boss.thing, two).1.waits,
        "the line in its own talk waits no more, whichever way the answer came"
    );
    let round = w.all(one).filter(|it| matches!(it.body, Body::Words { .. })).last().unwrap().id;
    assert_eq!(all.len(), 6, "{all:#?}");
    assert_eq!(short(&all[0]), (asked.1.id, true, one, boss.thing, Sent::Taken, false, Some(round)));
    assert_eq!(short(&all[1]), (asked.1.id, false, boss.thing, one, Sent::Taken, false, Some(asked.0)));
    assert_eq!((&*all[0].line, &*all[1].line), ("It is round.", "Is it round?"));
    assert!(all.windows(2).all(|two| two[0].n > two[1].n) && all[2..].iter().all(|it| !it.waits));
    // The rest of it, from any place on.
    assert_eq!(hops(&mut w, boss.thing, Some(all[2].n)).await.0, all[3..]);
    // One of them has only its own work in its list.
    assert_eq!(
        hops(&mut w, two, None).await.0.iter().map(|it| (it.id, it.answer)).collect::<Vec<_>>(),
        [(said2.id, false)]
    );
}

/// Its own program can write to its helpers. That is the same line as with our tool, and the helper's talk has it.
#[tokio::test]
async fn what_a_program_writes_to_its_own_helper_stands_there_like_ours() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    let call = |state| Call { tool: Tool::Agent, target: "Fruit".into(), state, ..Call::default() };
    boss.p.tell(Event::Call { part: "c1".into(), call: call(CallState::Running) }).await;
    let asked = Event::Began(Some("Remember a fruit.".into()));
    boss.p.tell(Event::Helper { part: "c1".into(), event: Box::new(asked) }).await;
    boss.p.tell(Event::Call { part: "c1".into(), call: call(CallState::Done) }).await;
    let told = |helper: Option<&str>, name: &str, no: Option<&str>| Event::Told {
        helper: helper.map(Into::into),
        name: name.into(),
        text: "It is banana.\nNot plum.".into(),
        no: no.map(Into::into),
    };
    boss.p.tell(told(Some("c1"), "a9f2", None)).await;
    boss.p.tell(told(None, "nobody", Some("No agent named nobody"))).await;
    let did = |w: &Window| {
        w.all(boss.thing)
            .filter_map(|it| if let Body::Did(did) = &it.body { Some(did.clone()) } else { None })
            .collect::<Vec<_>>()
    };
    w.until("both lines", |w| did(w).len() == 2).await;
    let fruit = w.things.values().find(|it| it.from == Some(boss.thing)).unwrap().clone();
    w.look_at(fruit.id).await;
    let all = did(&w);
    assert_eq!(
        (all[0].what, all[0].thing, &all[0].name, &all[0].no),
        (tools::What::Told, Some(fruit.id), &fruit.name, &None)
    );
    let said = all[0].said.clone().unwrap();
    assert_eq!((&*said.line, said.waits), ("It is banana.", false));
    let there = w.all(fruit.id).find(|it| it.id == said.id).unwrap();
    assert!(
        matches!(&there.body, Body::Said(it) if it.text == "It is banana.\nNot plum." && it.by == Who::Agent(boss.thing))
    );
    assert_eq!((all[1].thing, &*all[1].name, all[1].no.as_deref()), (None, "nobody", Some("No agent named nobody")));
    let (hops, _) = hops(&mut w, boss.thing, None).await;
    assert_eq!(hops.iter().map(|it| (it.id, it.to, it.sent)).collect::<Vec<_>>(), [(said.id, fruit.id, Sent::Taken)]);
}

/// An agent dies while its program works on a page. The page hears that nobody waits any more, and nothing is done there
/// a second time by itself.
#[tokio::test]
async fn who_dies_while_it_works_on_a_page_lets_go_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let boss = Boss::new(&mut w, &mut programs).await;
    boss.uses(&mut w, serde_json::from_value(serde_json::json!({"open": {"what": "https://shop.example"}})).unwrap())
        .await;
    w.until("the page", |w| w.things.values().any(|it| matches!(it.kind, Kind::Page { .. }))).await;
    let page = w.things.values().find(|it| matches!(it.kind, Kind::Page { .. })).unwrap().id;
    w.send(Up::Pages(vec![page]));
    let run = serde_json::json!({"run": {"page": nova_model::tools::short(page.0), "program": "press(1)"}});
    let want = serde_json::from_value(run).unwrap();
    w.send(Up::Get { id: 9, get: Get::Use(Use { proof: boss.p.proof.clone(), id: uuid::Uuid::now_v7(), want }) });
    w.until("the program", |w| w.pages.len() == 1).await;
    let Boss { thing, p, .. } = boss;
    drop(p);
    w.ended(thing, 1).await;
    w.until("the page is let go", |w| w.cuts == [w.pages[0].id]).await;
    // Its answer comes too late, and changes nothing.
    w.send(Up::Paged {
        id: w.pages[0].id,
        answer: PageAnswer { ok: true, text: "pressed".into(), ..Default::default() },
    });
    w.wait(1_000).await;
    assert_eq!((w.pages.len(), w.ends(thing).len()), (1, 1), "{:?}", w.ends(thing));
    w.assert_closed(thing);
}

enum CommandEnd {
    Exit,
    Unknown,
    Server,
    LateServer,
    ProgramGone,
}

async fn command_answer(end: CommandEnd) {
    let server = matches!(end, CommandEnd::Server);
    let unknown = matches!(end, CommandEnd::Unknown);
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let job =
        Call { tool: Tool::Run, target: "npm test".into(), behind: true, state: CallState::Running, ..Call::default() };
    p.tell(Event::Call { part: "job".into(), call: job.clone() }).await;
    p.tell(Event::Left(1, vec![job.target.clone()])).await;
    p.tell(Event::Serves(server)).await;
    p.words("one", "First answer").await;
    rests(&mut w, &boss).await;
    p.end(key, Why::Done).await;
    w.until("helper spoke", |w| w.ends(one).len() == 1).await;
    let partial = hears(&mut boss).await;
    let found = boss.uses(&mut w, Want::Find { words: String::new() }).await;
    assert!(partial.contains("First answer"), "{partial}");
    if server {
        assert!(partial.contains("is done") && !partial.contains("still waits"), "{partial}");
        assert_eq!(w.thing(one).fares(0), Fares::Done);
        return;
    }
    assert!(partial.contains("still waits for: npm test") && !partial.contains("is done"), "{partial}");
    assert_eq!(w.thing(one).fares(0), Fares::Waits);
    assert!(found.contains("waits for: npm test"), "{found}");
    rests(&mut w, &boss).await;
    if matches!(end, CommandEnd::LateServer | CommandEnd::ProgramGone) {
        if matches!(end, CommandEnd::LateServer) {
            p.tell(Event::Serves(true)).await;
        } else {
            drop(p);
        }
        let last = hears(&mut boss).await;
        assert!(!last.contains("First answer") && !last.contains("still waits"), "{last}");
        assert_eq!(last.contains("Exit status unknown"), matches!(end, CommandEnd::ProgramGone), "{last}");
        w.until("helper rests", |w| w.thing(one).fares(0) == Fares::Done).await;
        return;
    }
    p.tell(Event::Left(0, vec![])).await;
    p.tell(Event::Call {
        part: "job".into(),
        call: Call { state: CallState::Done, exit_unknown: unknown, report_exit: (!unknown).then_some(0), ..job },
    })
    .await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("no exit") };
    assert!(text.contains(if unknown { "Exit status unknown" } else { "exit code 0" }), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.words("two", "Final answer").await;
    p.end(key, Why::Done).await;
    let last = hears(&mut boss).await;
    assert!(last.contains("Final answer") && !last.contains("First answer") && !last.contains("still waits"), "{last}");
    assert_eq!(last.contains("Exit status unknown"), unknown, "{last}");
    w.until("helper finished", |w| w.thing(one).fares(0) == Fares::Done).await;
}

#[tokio::test]
async fn command_wait_reaches_parent_twice() {
    command_answer(CommandEnd::Exit).await;
}

#[tokio::test]
async fn command_wait_unknown_ends_the_wait() {
    command_answer(CommandEnd::Unknown).await;
}

#[tokio::test]
async fn command_wait_excludes_servers() {
    command_answer(CommandEnd::Server).await;
}

#[tokio::test]
async fn command_wait_ends_when_a_server_is_recognized() {
    command_answer(CommandEnd::LateServer).await;
}

#[tokio::test]
async fn command_wait_program_loss_preserves_the_handoff() {
    command_answer(CommandEnd::ProgramGone).await;
}

fn job(target: &str) -> Call {
    Call { tool: Tool::Run, target: target.into(), behind: true, state: CallState::Running, ..Call::default() }
}

async fn heard_within(boss: &mut Boss, ms: u64) -> Option<String> {
    tokio::time::timeout(Duration::from_millis(ms), hears(boss)).await.ok()
}

/// Leaves a command behind and answers "First answer".
async fn leaves(p: &Program, key: String, what: &str) {
    p.tell(Event::Call { part: "job".into(), call: job(what) }).await;
    p.tell(Event::Left(1, vec![what.into()])).await;
    p.tell(Event::Serves(false)).await;
    p.words("one", "First answer").await;
    p.end(key, Why::Done).await;
}

/// Claude Code and Grok: the command ends, and the program wakes by itself with the final answer.
async fn own_wake(left_first: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    leaves(&p, key, "npm test").await;
    w.until("helper spoke", |w| w.ends(one).len() == 1).await;
    println!("BOSS 1: {}", hears(&mut boss).await);
    rests(&mut w, &boss).await;
    if left_first {
        p.tell(Event::Left(0, vec![])).await;
    }
    p.tell(Event::Call { part: "job".into(), call: Call { state: CallState::Done, ..job("npm test") } }).await;
    p.tell(Event::Began(None)).await;
    w.wait(300).await;
    p.words("two", "Final answer: 3 tests are red").await;
    p.tell(Event::Left(0, vec![])).await;
    p.tell(Event::Ended(None, Why::Done)).await;
    w.wait(1000).await;
    println!("{left_first}: ENDS of helper {:?} words {:?} program gone {}", w.ends(one), w.words(one), p.is_gone());
    let mut all = String::new();
    while let Some(more) = heard_within(&mut boss, 4000).await {
        println!("{left_first}: BOSS more: {more}");
        all += &more;
        rests(&mut w, &boss).await;
    }
    assert!(all.contains("Final answer"), "the parent never got the final answer, only: {all}");
}

#[tokio::test]
async fn gate_a_helper_that_wakes_by_itself_gives_its_final_answer() {
    own_wake(false).await;
}

#[tokio::test]
async fn gate_a_helper_that_is_about_to_wake_gives_its_final_answer() {
    own_wake(true).await;
}

/// The row goes to every window at each change, and the names stand in the message to the parent.
#[tokio::test]
async fn command_wait_names_eight_and_says_how_many_more() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::by(folder.path(), &[&a], Limits::default(), Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    let all: Vec<_> = (0..11).map(|n| format!("run-{n} {}", "x".repeat(200))).collect();
    for name in &all {
        p.tell(Event::Call { part: name.clone(), call: job(name) }).await;
    }
    p.tell(Event::Left(all.len(), all.clone())).await;
    p.words("w", "Ready").await;
    p.end(key, Why::Done).await;
    w.until("its row says for what it waits", |w| !w.thing(one).commands.is_empty()).await;
    let text = hears(&mut boss).await;
    let names = w.thing(one).commands.clone();
    assert_eq!(names.len(), 9, "{names:?}");
    assert!(names[..8].iter().all(|it| it.starts_with("run-") && it.chars().count() <= 100), "{names:?}");
    assert_eq!(names[8], "and 3 more");
    assert!(text.contains(&names.join(", ")), "{text}");
}

/// `say` with `wait` to its own helper, which answers and leaves a watcher: the answer was there at the end of the turn.
#[tokio::test]
async fn gate_who_asked_with_wait_hears_the_answer() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { hold: Duration::from_secs(2), helpers: |_, _| Some(9), ..Limits::default() };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    boss.ends().await;
    w.until("boss rests", |w| w.ends(boss.thing).len() == 1).await;
    p.words("w", "Ready").await;
    p.end(key, Why::Done).await;
    println!("FIRST {}", hears(&mut boss).await);
    let want = Want::Say {
        to: nova_model::tools::short(one.0),
        words: "What is the port?".into(),
        when: Default::default(),
        wait: true,
        wake: false,
        take: false,
        model: None,
    };
    let id = uuid::Uuid::now_v7();
    w.send(Up::Get { id: 0, get: Get::Use(Use { proof: boss.p.proof.clone(), id, want }) });
    let mut p = programs.next().await;
    let key = p.begin().await;
    leaves(&p, key, "tsc --watch").await;
    w.ended(one, 2).await;
    w.wait(4000).await;
    println!("GOT {:?} NO {:?}", w.got.last(), w.no.last());
    let held = w.got.iter().any(|it| matches!(it, Got::Used { text, .. } if text.contains("First answer")));
    boss.ends().await;
    let came = heard_within(&mut boss, 8000).await;
    println!("CAME {came:?}; boss row {:?} {:?}", w.thing(boss.thing).mark, w.thing(boss.thing).line);
    assert!(held || came.is_some_and(|it| it.contains("First answer")), "nobody ever told the answer");
}

/// The person stops a session that waits for its command.
#[tokio::test]
async fn gate_stop_ends_the_wait() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let one = w.thread_with(pick_of("a")).await;
    w.say(one, "Work").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    leaves(&p, key, "tsc --watch").await;
    w.ended(one, 1).await;
    w.until("waits", |w| w.thing(one).fares(0) == Fares::Waits).await;
    println!("BEFORE {:?} {:?} {:?}", w.thing(one).fares(0), w.thing(one).commands, w.thing(one).mark);
    w.ok(Act::Stop { thing: one }).await;
    w.wait(500).await;
    let told = tokio::time::timeout(Duration::from_millis(2000), p.hear()).await.ok();
    let it = w.thing(one);
    println!(
        "AFTER {:?} commands {:?} background {:?} mark {:?} line {:?} busy {} program heard {told:?}",
        it.fares(0),
        it.commands,
        it.background,
        it.mark,
        it.line,
        it.busy()
    );
    println!(
        "CALLS {:?}",
        w.all(one).filter_map(|i| if let Body::Call(c) = &i.body { Some(c.state) } else { None }).collect::<Vec<_>>()
    );
    assert!(told.is_some() || it.fares(0) != Fares::Waits, "still waits, and its program was told nothing");
}

/// The line of a helper breaks once while its command runs on. Nova lets it go on by itself.
#[tokio::test]
async fn gate_the_exit_is_told_after_a_second_try() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    p.tell(Event::Call { part: "job".into(), call: job("npm test") }).await;
    p.tell(Event::Left(1, vec!["npm test".into()])).await;
    p.end(key, Why::Failed("The network connection was lost".into())).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!() };
    println!("AGAIN {text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.words("w", "I wait for the tests").await;
    p.end(key, Why::Done).await;
    w.until("helper spoke", |w| w.ends(one).len() == 2).await;
    w.wait(300).await;
    println!("ROW fares {:?} commands {:?}", w.thing(one).fares(0), w.thing(one).commands);
    println!("BOSS {:?}", heard_within(&mut boss, 4000).await);
    boss.ends().await;
    p.tell(Event::Call {
        part: "job".into(),
        call: Call { state: CallState::Failed, report_exit: Some(3), ..job("npm test") },
    })
    .await;
    w.wait(300).await;
    let told = tokio::time::timeout(Duration::from_millis(3000), p.hear()).await.ok();
    println!("HELPER heard {told:?}");
    if let Some(told) = &told {
        assert!(matches!(told, Tell::Say { text, .. } if text.contains("exit code 3")), "{told:?}");
    }
    // The boss asks again. Is the exit in that?
    let say = Want::Say {
        to: "Builder".into(),
        words: "How did it go?".into(),
        when: Default::default(),
        wait: false,
        wake: false,
        take: false,
        model: None,
    };
    if told.is_none() {
        w.say(boss.thing, "Ask it").await;
        boss.p.begin().await;
        println!("SAY {}", boss.uses(&mut w, say).await);
        let next = if p.is_gone() { programs.next().await.hear().await } else { p.hear().await };
        println!("HELPER next {next:?}");
        assert!(
            matches!(&next, Tell::Say { text, .. } if text.contains("exit code 3")),
            "the exit is never told to a helper"
        );
    }
}

/// A helper waits for a watcher that a helper of its own left: does the one above hear anything?
#[tokio::test]
async fn gate_a_watcher_of_a_helper_holds_nobody_for_ever() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut top = Boss::new(&mut w, &mut programs).await;
    let mid = top.starts(&mut w, "Middle", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let mut middle = Boss { thing: mid, p, key };
    middle.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &middle).await;
    rests(&mut w, &top).await;
    leaves(&p, key, "tsc --watch").await;
    middle.p = programs.next().await;
    println!("MIDDLE {}", hears(&mut middle).await);
    middle.p.words("m", "All is built").await;
    rests(&mut w, &middle).await;
    let came = heard_within(&mut top, 8000).await;
    println!("TOP {came:?}, middle {:?} {:?}", w.thing(mid).mark, w.thing(mid).line);
    assert!(came.is_some(), "the one above never hears that Middle is done");
}

/// Nova ends while a helper waits: what do its session and the helper hear after the next start?
#[tokio::test]
async fn gate_after_a_restart_in_the_wait() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    leaves(&p, key, "npm test").await;
    w.until("helper spoke", |w| w.ends(one).len() == 1).await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: npm test"), "{first}");
    rests(&mut w, &boss).await;
    let top = boss.thing;
    drop(w);
    drop(host);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    w.look_at(one).await;
    w.look_at(top).await;
    // The helper goes on with what became of its command, and only what it says then goes to the one who asked.
    let mut n = programs.next().await;
    let Tell::Say { key, text, .. } = n.hear().await else { panic!("not a message") };
    assert!(text.contains("Nova ended, and what you waited for") && text.contains("npm test"), "{text}");
    assert!(w.thing(one).commands.is_empty(), "{:?}", w.thing(one).commands);
    assert!(programs.none(), "the one who asked is not woken before that");
    n.tell(Event::Began(Some(key.clone()))).await;
    n.words("again", "I ran the tests again, all pass").await;
    n.end(key, Why::Done).await;
    let mut n = programs.next().await;
    let Tell::Say { text, .. } = n.hear().await else { panic!("not a message") };
    assert!(text.contains("I ran the tests again, all pass"), "{text}");
    w.until("it waits for nothing", |w| w.thing(one).fares(0) == Fares::Done).await;
    w.wait(1000).await;
    assert!(programs.none(), "nobody else is woken");
}

/// Two commands ran, one of them for ever. What came of the other is told all the same, up to the first who asked.
#[tokio::test]
async fn what_came_of_one_command_is_told_though_another_never_ends() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut top = Boss::new(&mut w, &mut programs).await;
    let mid = top.starts(&mut w, "Middle", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let mut middle = Boss { thing: mid, p, key };
    middle.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &middle).await;
    rests(&mut w, &top).await;
    p.tell(Event::Call { part: "watch".into(), call: job("tsc --watch") }).await;
    p.tell(Event::Call { part: "job".into(), call: job("npm test") }).await;
    p.tell(Event::Left(2, vec!["tsc --watch".into(), "npm test".into()])).await;
    p.words("one", "First answer").await;
    p.end(key, Why::Done).await;
    middle.p = programs.next().await;
    let first = hears(&mut middle).await;
    assert!(first.contains("First answer") && first.contains("npm test"), "{first}");
    middle.p.words("m", "The tests still run").await;
    rests(&mut w, &middle).await;
    let first = hears(&mut top).await;
    assert!(first.contains("The tests still run"), "{first}");
    rests(&mut w, &top).await;

    p.tell(Event::Call { part: "job".into(), call: Call { state: CallState::Failed, ..job("npm test") } }).await;
    p.tell(Event::Left(1, vec!["tsc --watch".into()])).await;
    p.tell(Event::Began(None)).await;
    p.words("two", "Three tests are red").await;
    p.tell(Event::Ended(None, Why::Done)).await;
    if middle.p.is_gone() {
        middle.p = programs.next().await;
    }
    let last = hears(&mut middle).await;
    assert!(last.contains("Three tests are red") && last.contains("tsc --watch"), "{last}");
    assert!(!last.contains("First answer"), "{last}");
    middle.p.words("n", "So it is not done").await;
    rests(&mut w, &middle).await;
    let last = hears(&mut top).await;
    assert!(last.contains("So it is not done") && !last.contains("still run"), "{last}");
}

/// The command ends without an exit code, and the program does not wake by itself. Whoever was told that it waits hears that
/// nothing more comes, and the program is let go.
#[tokio::test]
async fn a_program_that_does_not_wake_holds_nobody() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { wakes: Duration::from_millis(1_500), ..limits(|_, _| Some(9)) };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    leaves(&p, key, "npm test").await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: npm test"), "{first}");
    rests(&mut w, &boss).await;
    p.tell(Event::Call { part: "job".into(), call: Call { state: CallState::Done, ..job("npm test") } }).await;
    p.tell(Event::Left(0, vec![])).await;
    w.until("it waits for nothing", |w| w.thing(one).fares(0) == Fares::Done).await;
    assert!(!p.is_gone(), "it may still wake");
    let last = hears(&mut boss).await;
    assert!(last.contains("is done.") && !last.contains("First answer"), "{last}");
    tokio::time::timeout(Duration::from_secs(5), async {
        while !p.is_gone() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("its place is for the next");
}

/// At rest it ends what is waited for, whoever runs that, and whoever asked hears that nothing more comes. While the command
/// has not ended a second press is another try, and after that there is nothing to stop.
#[tokio::test]
async fn stop_at_rest_ends_the_command_and_a_second_press_says_how_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    leaves(&p, key, "tsc --watch").await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: tsc --watch"), "{first}");
    rests(&mut w, &boss).await;
    let runs = Event::Call { part: "job".into(), call: Call { result: NOT_ENDED.into(), ..job("tsc --watch") } };
    for said in [Some(runs), None] {
        w.until("it waits", |w| w.thing(one).fares(0) == Fares::Waits).await;
        w.ok(Act::Stop { thing: one }).await;
        assert_eq!(p.hear().await, Tell::StopCall("job".into()));
        if let Some(said) = said {
            p.tell(said).await;
            let stays = |w: &Window| w.all(one).any(|i| matches!(&i.body, Body::Call(c) if c.result == NOT_ENDED));
            w.until("it says that it runs on", stays).await;
        }
    }
    let early = heard_within(&mut boss, 1_000).await;
    assert!(early.is_none(), "it still runs, and whoever waits heard: {early:?}");
    p.tell(Event::Call { part: "job".into(), call: Call { state: CallState::CutOff, ..job("tsc --watch") } }).await;
    p.tell(Event::Left(0, vec![])).await;
    let last = hears(&mut boss).await;
    assert!(last.contains("stopped") && !last.contains("First answer"), "{last}");
    w.until("nothing runs", |w| w.thing(one).fares(0) == Fares::Done).await;
    assert_eq!(w.no(Act::Stop { thing: one }).await, NoCode::Late);
}

/// A server is nothing to wait for: it stays when the test beside it is stopped.
#[tokio::test]
async fn stop_at_rest_leaves_a_server_alone() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let one = w.thread_with(pick_of("a")).await;
    w.say(one, "Work").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.tell(Event::Call { part: "server".into(), call: job("npm run dev") }).await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    p.tell(Event::Serves(true)).await;
    p.end(key, Why::Done).await;
    w.ended(one, 1).await;
    w.say(one, "And the tests").await;
    let key = p.begin().await;
    p.tell(Event::Call { part: "job".into(), call: job("npm test") }).await;
    p.tell(Event::Left(2, vec!["npm run dev".into(), "npm test".into()])).await;
    p.tell(Event::Serves(false)).await;
    p.end(key, Why::Done).await;
    w.until("it waits", |w| w.thing(one).commands == ["npm test"]).await;
    w.ok(Act::Stop { thing: one }).await;
    assert_eq!(p.hear().await, Tell::StopCall("job".into()));
    let more = tokio::time::timeout(Duration::from_millis(500), p.hear()).await;
    assert!(more.is_err(), "{more:?}");
}

/// Its turn went wrong for good, so the exit wakes nobody. It comes once, with what is said to it next, whoever says that.
#[tokio::test]
async fn what_is_held_back_comes_with_the_next_message_of_whoever_asked() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    p.tell(Event::Call { part: "job".into(), call: job("npm test") }).await;
    p.tell(Event::Left(1, vec!["npm test".into()])).await;
    p.end(key, Why::Failed("It cannot go on.".into())).await;
    let first = hears(&mut boss).await;
    assert!(first.contains("It cannot go on."), "{first}");
    let over = Call { state: CallState::Failed, report_exit: Some(3), ..job("npm test") };
    p.tell(Event::Call { part: "job".into(), call: over }).await;
    let ended = |w: &Window| w.all(one).any(|i| matches!(&i.body, Body::Call(c) if c.state == CallState::Failed));
    w.until("the command has ended", ended).await;
    for (words, times) in [("Try it again", 1), ("And now?", 0)] {
        let say = Want::Say {
            to: tools::short(one.0),
            words: words.into(),
            when: Default::default(),
            wait: false,
            wake: false,
            take: false,
            model: None,
        };
        boss.uses(&mut w, say).await;
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("no message") };
        assert!(text.contains(words), "{text}");
        assert_eq!(text.matches("exit code 3").count(), times, "{text}");
        p.tell(Event::Began(Some(key.clone()))).await;
        let before = w.ends(one).len();
        p.end(key, Why::Done).await;
        w.until("it is done", |w| w.ends(one).len() > before).await;
    }
}

/// The person puts a session away whose helper waits for a command. That is over with it, and wakes nobody.
#[tokio::test]
async fn what_is_put_away_in_the_wait_is_not_woken() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    leaves(&p, key, "npm test").await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: npm test"), "{first}");
    rests(&mut w, &boss).await;
    w.ok(Act::Settle { id: boss.thing, settled: true, at: None }).await;
    w.until("nothing is waited for", |w| w.thing(one).commands.is_empty()).await;
    w.wait(2_500).await;
    assert_eq!((w.ends(boss.thing).len(), w.busy(boss.thing)), (2, false));
    let said = w.all(boss.thing).filter(|it| matches!(it.body, Body::Said(_))).count();
    assert_eq!(said, 2, "the person's message and the first answer");
}

/// The helper left its tests running, and then asks its session something. Both are done: nobody wakes nobody any more.
#[tokio::test]
async fn two_that_asked_each_other_come_to_rest() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    leaves(&p, key, "npm test").await;
    hears(&mut boss).await;
    rests(&mut w, &boss).await;
    // The tests end, and the helper wakes and asks its session.
    p.tell(Event::Call {
        part: "job".into(),
        call: Call { state: CallState::Done, report_exit: Some(0), ..job("npm test") },
    })
    .await;
    p.tell(Event::Left(0, vec![])).await;
    let Tell::Say { key, .. } = p.hear().await else { panic!("no exit") };
    p.tell(Event::Began(Some(key.clone()))).await;
    let mut helper = Boss { thing: one, p, key };
    let say = Want::Say {
        to: tools::short(boss.thing.0),
        words: "Which port do you want?".into(),
        when: Default::default(),
        wait: true,
        wake: false,
        take: false,
        model: None,
    };
    let id = uuid::Uuid::now_v7();
    w.send(Up::Get { id: 0, get: Get::Use(Use { proof: helper.p.proof.clone(), id, want: say }) });
    hears(&mut boss).await;
    boss.p.words("b", "Port 80").await;
    rests(&mut w, &boss).await;
    w.wait(1000).await;
    helper.p.words("h", "All is done").await;
    rests(&mut w, &helper).await;
    // From here on nobody asks anything and nothing runs.
    let mut wakes = 0;
    for _ in 0..4 {
        if heard_within(&mut boss, 6000).await.is_none() {
            break;
        }
        wakes += 1;
        boss.p.words("x", "Fine").await;
        rests(&mut w, &boss).await;
        if helper.p.is_gone() {
            let Ok(next) = tokio::time::timeout(Duration::from_secs(6), programs.next()).await else { break };
            helper.p = next;
        }
        if heard_within(&mut helper, 6000).await.is_none() {
            break;
        }
        wakes += 1;
        helper.p.words("y", "Fine, too").await;
        rests(&mut w, &helper).await;
    }
    assert!(wakes <= 2, "they wake each other without end: {wakes} times so far");
}

/// The one in the middle told that it waits for its helper. The person puts it away.
#[tokio::test]
async fn who_waited_for_one_that_is_put_away_hears_that_it_is_over() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut top = Boss::new(&mut w, &mut programs).await;
    let mid = top.starts(&mut w, "Middle", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let mut middle = Boss { thing: mid, p, key };
    middle.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &middle).await;
    rests(&mut w, &top).await;
    leaves(&p, key, "npm test").await;
    middle.p = programs.next().await;
    hears(&mut middle).await;
    middle.p.words("m", "The tests still run").await;
    rests(&mut w, &middle).await;
    let first = hears(&mut top).await;
    assert!(first.contains("still waits for: "), "{first}");
    rests(&mut w, &top).await;
    w.ok(Act::Settle { id: mid, settled: true, at: None }).await;
    let last = heard_within(&mut top, 8000).await;
    assert!(last.is_some(), "the one above was told that Middle waits, and never hears that this is over");
}

/// A server and a test. The person ends the test alone: whoever was told that it waits hears that this is over.
#[tokio::test]
async fn a_server_beside_the_test_keeps_nobody_waiting() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { wakes: Duration::from_millis(1_000), ..limits(|_, _| Some(9)) };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    p.tell(Event::Call { part: "server".into(), call: job("npm run dev") }).await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    p.tell(Event::Serves(true)).await;
    p.tell(Event::Call { part: "job".into(), call: job("npm test") }).await;
    p.tell(Event::Left(2, vec!["npm run dev".into(), "npm test".into()])).await;
    p.tell(Event::Serves(false)).await;
    p.words("one", "First answer").await;
    p.end(key, Why::Done).await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: npm test"), "{first}");
    rests(&mut w, &boss).await;
    let call = w.all(one).find(|i| matches!(&i.body, Body::Call(c) if c.target == "npm test")).unwrap().id;
    w.ok(Act::StopCall { thing: one, call }).await;
    assert_eq!(p.hear().await, Tell::StopCall("job".into()));
    p.tell(Event::Call { part: "job".into(), call: Call { state: CallState::CutOff, ..job("npm test") } }).await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    p.tell(Event::Serves(true)).await;
    w.until("it waits for nothing", |w| w.thing(one).fares(0) == Fares::Done).await;
    let last = heard_within(&mut boss, 8000).await;
    assert!(last.is_some(), "its row says Done, and whoever was told that it waits never hears that");
}

/// The person stopped the turn that began the server, before anybody knew that it is one. It goes on, and a later Stop at
/// rest is for the test beside it.
#[tokio::test]
async fn stop_at_rest_leaves_a_server_of_a_stopped_turn_alone() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let one = w.thread_with(pick_of("a")).await;
    w.say(one, "Work").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.tell(Event::Call { part: "server".into(), call: job("npm run dev") }).await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    w.until("it runs", |w| w.all(one).any(|i| matches!(i.body, Body::Call(_)))).await;
    w.ok(Act::Stop { thing: one }).await;
    assert_eq!(p.hear().await, Tell::Stop);
    p.end(key, Why::Stopped).await;
    w.ended(one, 1).await;
    p.tell(Event::Serves(true)).await;
    w.until("a server", |w| w.thing(one).background.as_ref().is_some_and(|it| it.serves)).await;
    w.say(one, "And the tests").await;
    let key = p.begin().await;
    p.tell(Event::Call { part: "job".into(), call: job("npm test") }).await;
    p.tell(Event::Left(2, vec!["npm run dev".into(), "npm test".into()])).await;
    p.tell(Event::Serves(false)).await;
    p.end(key, Why::Done).await;
    w.until("it waits", |w| w.thing(one).commands == ["npm test"]).await;
    w.ok(Act::Stop { thing: one }).await;
    let mut told = vec![];
    while let Ok(it) = tokio::time::timeout(Duration::from_millis(1500), p.hear()).await {
        told.push(it);
    }
    assert_eq!(told, [Tell::StopCall("job".into())], "a server is ended with it");
}

/// Middle left a command of its own, and a helper that left one, too. Its own ends first: its program has time to say what came
/// of that, though the helper's answer is still to come.
#[tokio::test]
async fn one_that_waits_for_its_helper_too_says_what_came_of_its_own_command() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut top = Boss::new(&mut w, &mut programs).await;
    let mid = top.starts(&mut w, "Middle", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let mut middle = Boss { thing: mid, p, key };
    middle.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &top).await;
    middle.p.tell(Event::Call { part: "own".into(), call: job("cargo test") }).await;
    middle.p.tell(Event::Left(1, vec!["cargo test".into()])).await;
    rests(&mut w, &middle).await;
    leaves(&p, key, "npm test").await;
    hears(&mut middle).await;
    rests(&mut w, &middle).await;
    let first = hears(&mut top).await;
    assert!(first.contains("cargo test") && first.contains("Builder"), "{first}");
    rests(&mut w, &top).await;
    middle.p.tell(Event::Call { part: "own".into(), call: Call { state: CallState::Done, ..job("cargo test") } }).await;
    middle.p.tell(Event::Left(0, vec![])).await;
    w.until("its own is over", |w| w.thing(mid).commands.is_empty()).await;
    w.wait(500).await;
    assert!(!middle.p.is_gone(), "it is let go before it could say what came of its own command");
}

/// Stop comes while the program of its next turn still starts. Whoever was told that it waits hears that this is over.
#[tokio::test]
async fn who_waited_for_one_that_is_stopped_before_its_turn_hears_that_it_is_over() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { wakes: Duration::from_millis(500), ..limits(|_, _| Some(9)) };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let mut top = Boss::new(&mut w, &mut programs).await;
    let mid = top.starts(&mut w, "Middle", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let mut middle = Boss { thing: mid, p, key };
    middle.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &middle).await;
    rests(&mut w, &top).await;
    leaves(&p, key, "npm test").await;
    middle.p = programs.next().await;
    hears(&mut middle).await;
    rests(&mut w, &middle).await;
    let first = hears(&mut top).await;
    assert!(first.contains("still waits for: "), "{first}");
    rests(&mut w, &top).await;
    w.until("its program is gone", |_| middle.p.is_gone()).await;
    a.slow.store(3_000, std::sync::atomic::Ordering::SeqCst);
    w.say(mid, "And now?").await;
    w.until("it starts", |w| w.busy(mid)).await;
    w.ok(Act::Stop { thing: mid }).await;
    let last = heard_within(&mut top, 8_000).await;
    assert!(last.is_some(), "the one above was told that Middle waits, and never hears that this is over");
}

/// It left a command and waits for its helper. After Stop it waits for nothing, and whoever asked it hears that.
#[tokio::test]
async fn stop_lays_one_to_rest_that_left_a_command_and_waits_for_its_helper() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut top = Boss::new(&mut w, &mut programs).await;
    let mid = top.starts(&mut w, "Middle", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let middle = Boss { thing: mid, p, key };
    middle.starts(&mut w, "Builder", "a").await;
    let mut builder = programs.next().await;
    builder.begin().await;
    rests(&mut w, &top).await;
    middle.p.tell(Event::Call { part: "job".into(), call: job("npm test") }).await;
    middle.p.tell(Event::Left(1, vec!["npm test".into()])).await;
    rests(&mut w, &middle).await;
    w.until("it waits for its helper", |w| w.things[&mid].line == "Waits for Builder").await;
    w.ok(Act::Stop { thing: mid }).await;
    w.wait(1000).await;
    assert!(!w.busy(mid), "after Stop it still says: {}", w.things[&mid].line);
    let text = heard_within(&mut top, 5000).await;
    assert!(text.is_some_and(|it| it.contains("\"Middle\"")), "whoever asked it never hears");
}

/// Its program wakes by itself again and again, as at each line of a watcher, and nothing that it waits for has ended.
/// Whoever asked knows already that it waits, and pays for no turn at each of these.
#[tokio::test]
async fn one_that_wakes_by_itself_for_ever_wakes_nobody_else_each_time() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    leaves(&p, key, "tsc --watch").await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: tsc --watch"), "{first}");
    rests(&mut w, &boss).await;
    for n in 2..5 {
        p.tell(Event::Began(None)).await;
        p.words(&format!("w{n}"), "Nothing new").await;
        p.tell(Event::Ended(None, Why::Done)).await;
        w.until("it rests again", |w| w.ends(one).len() == n).await;
    }
    let more = heard_within(&mut boss, 1_500).await;
    assert!(more.is_none(), "nothing has ended, and whoever asked was woken: {more:?}");
    // What it waits for ends, and that is told.
    p.tell(Event::Call { part: "job".into(), call: Call { state: CallState::Done, ..job("tsc --watch") } }).await;
    p.tell(Event::Left(0, vec![])).await;
    p.tell(Event::Began(None)).await;
    p.words("last", "All is built").await;
    p.tell(Event::Ended(None, Why::Done)).await;
    let last = hears(&mut boss).await;
    assert!(last.contains("is done") && last.contains("All is built") && !last.contains("Nothing new"), "{last}");
}

/// The tests have ended and its program does not wake. A server beside them prints on and on, and holds nobody with that.
#[tokio::test]
async fn a_server_that_prints_for_ever_keeps_nobody_waiting() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { wakes: Duration::from_millis(1_000), ..limits(|_, _| Some(9)) };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    p.tell(Event::Call { part: "server".into(), call: job("npm run dev") }).await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    p.tell(Event::Serves(true)).await;
    leaves(&p, key, "npm test").await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: npm test"), "{first}");
    rests(&mut w, &boss).await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    p.tell(Event::Call { part: "job".into(), call: Call { state: CallState::Done, ..job("npm test") } }).await;
    let prints = async {
        for n in 0.. {
            let call = Call { out: format!("GET /{n}"), ..job("npm run dev") };
            p.tell(Event::Call { part: "server".into(), call }).await;
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    let last = tokio::select! {
        last = heard_within(&mut boss, 6_000) => last,
        () = prints => None,
    };
    assert!(last.is_some_and(|it| it.contains("is done.")), "it waits as long as the server prints");
}

/// Another agent took over the session while the command of the first one ran. Whoever was told that it waits hears that this
/// is over, and does not wait until the program of the second one is let go.
#[tokio::test]
async fn the_command_of_the_agent_before_keeps_nobody_waiting() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let limits = Limits { wakes: Duration::from_millis(500), ..limits(|_, _| Some(9)) };
    let _host = Here::by(folder.path(), &[&a, &b], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    // No helper of it: its program stays for a while.
    let (one, workspace) = (ThingId::new(), w.thing(boss.thing).workspace);
    w.ok(Act::Make { id: one, workspace, kind: Kind::Thread { pick: Some(pick_of("a")) }, name: None }).await;
    w.look_at(one).await;
    w.say(one, "Test it").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    leaves(&p, key, "npm test").await;
    w.until("it waits", |w| w.thing(one).commands == ["npm test"]).await;
    w.ok(Act::Pick { id: one, pick: pick_of("b") }).await;
    w.say(one, "Go on with it").await;
    let mut q = others.next().await;
    let key = q.begin().await;
    q.end(key, Why::Done).await;
    w.ended(one, 2).await;
    let say = Want::Say {
        to: tools::short(one.0),
        words: "How is it?".into(),
        when: Default::default(),
        wait: true,
        wake: false,
        take: false,
        model: None,
    };
    let id = uuid::Uuid::now_v7();
    w.send(Up::Get { id: 0, get: Get::Use(Use { proof: boss.p.proof.clone(), id, want: say }) });
    let key = q.begin().await;
    rests(&mut w, &boss).await;
    q.words("w", "The tests run").await;
    q.end(key, Why::Done).await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: npm test"), "{first}");
    rests(&mut w, &boss).await;
    w.wait(1_000).await;
    p.tell(Event::Call { part: "job".into(), call: Call { state: CallState::Done, ..job("npm test") } }).await;
    p.tell(Event::Left(0, vec![])).await;
    let last = heard_within(&mut boss, 6_000).await;
    assert!(last.is_some_and(|it| it.contains("is done.")), "nobody says that it waits for nothing any more");
}

/// A helper within its own program goes on behind the turn, as with Claude Code. What comes of it is a last answer, too.
#[tokio::test]
async fn one_whose_own_helper_goes_on_gives_its_last_answer() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    let look = Call { tool: Tool::Agent, ..job("Look at the tests") };
    for behind in [false, true] {
        p.tell(Event::Call { part: "look".into(), call: Call { behind, ..look.clone() } }).await;
    }
    p.tell(Event::Left(1, vec!["Look at the tests".into()])).await;
    p.tell(Event::Serves(false)).await;
    p.words("one", "I have somebody look").await;
    p.end(key, Why::Done).await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: Look at the tests"), "{first}");
    w.until("its row says that it waits", |w| w.thing(one).fares(0) == Fares::Waits).await;
    rests(&mut w, &boss).await;
    p.tell(Event::Call { part: "look".into(), call: Call { state: CallState::Done, ..look } }).await;
    p.tell(Event::Left(0, vec![])).await;
    p.tell(Event::Began(None)).await;
    p.words("two", "Three tests are red").await;
    p.tell(Event::Ended(None, Why::Done)).await;
    let last = hears(&mut boss).await;
    assert!(last.contains("is done") && last.contains("Three tests are red"), "{last}");
}

/// Its program ends while the helper within it goes on. Whoever was told that it waits hears that this is over.
#[tokio::test]
async fn one_whose_own_helper_is_cut_off_keeps_nobody_waiting() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = here(folder.path(), &[&a], |_, _| Some(9));
    let mut w = Window::open(folder.path());
    let mut boss = Boss::new(&mut w, &mut programs).await;
    let one = boss.starts(&mut w, "Builder", "a").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    rests(&mut w, &boss).await;
    let look = Call { tool: Tool::Agent, ..job("Look at the tests") };
    p.tell(Event::Call { part: "look".into(), call: look }).await;
    p.tell(Event::Left(1, vec!["Look at the tests".into()])).await;
    p.end(key, Why::Done).await;
    let first = hears(&mut boss).await;
    assert!(first.contains("still waits for: Look at the tests"), "{first}");
    rests(&mut w, &boss).await;
    drop(p);
    let last = hears(&mut boss).await;
    assert!(last.contains("cut off") && !last.contains("Exit status"), "{last}");
    w.until("it waits for nothing", |w| w.thing(one).commands.is_empty()).await;
    assert!(!w.notes(one).iter().any(|it| it.contains("Exit status")), "{:?}", w.notes(one));
}
