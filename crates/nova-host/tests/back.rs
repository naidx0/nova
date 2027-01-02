//! Whoever comes back to a talk after a while writes, and sees at once that it goes. When it cannot go yet the talk says why
//! and until when, and it goes by itself, once.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_host::Limits;
use nova_model::*;
use std::{
    path::Path,
    sync::atomic::Ordering::Relaxed,
    time::{Duration, Instant},
};

const NONE: Duration = Duration::ZERO;
const HOUR: Ms = 3_600_000;

fn ms(it: u64) -> Duration {
    Duration::from_millis(it)
}

/// The seven, as their drivers are: whether each says what it left running.
const SEVEN: [(&str, bool); 7] = [
    ("claude", true),
    ("codex", false),
    ("antigravity", false),
    ("grok", false),
    ("omp", true),
    ("devin", false),
    ("opencode", false),
];

/// What one saw from the press on.
#[derive(Default)]
struct Seen {
    /// The first sign that it goes, and the first word of the answer.
    sign: Option<Duration>,
    word: Option<Duration>,
    /// What stood there at the end of the first second.
    line: String,
    programs: usize,
    arrived: usize,
}

impl Seen {
    fn row(&self, what: &str) {
        let time = |it: Option<Duration>| it.map_or("never".into(), |it| format!("{} ms", it.as_millis()));
        let (sign, word) = (time(self.sign), time(self.word));
        println!("| {what} | {sign} | {word} | {} | {} | {} |", self.programs, self.arrived, self.line);
    }
}

fn line(w: &Window, thing: ThingId) -> String {
    let it = w.thing(thing);
    let until = it.limit.and_then(|it| it.until).map_or("", |_| ", with the time");
    format!("{:?}: {}{until}", it.mark, it.line)
}

/// Writes, and looks for a second. Every program that begins meanwhile answers, but for the first `silent`.
async fn writes(w: &mut Window, thing: ThingId, programs: &mut Programs, old: Option<Program>, silent: bool) -> Seen {
    let (began, words) = (Instant::now(), w.words(thing).len());
    let (item, act) = say(thing, "I am back");
    w.send(Up::Do(Do { id: ActId::new(), act }));
    let mut seen = Seen::default();
    let mut all: Vec<Program> = old.into_iter().collect();
    let olds = all.len();
    let mut end = ms(1_000);
    while began.elapsed() < end {
        w.wait(5).await;
        if seen.sign.is_none() && w.sent(item).is_some() && w.busy(thing) {
            seen.sign = Some(began.elapsed());
        }
        if seen.word.is_none() && w.words(thing).len() > words {
            seen.word = Some(began.elapsed());
        }
        if let Some(new) = programs.came() {
            seen.programs += 1;
            all.push(new);
        }
        for (n, p) in all.iter_mut().enumerate() {
            while let Ok(told) = p.told.try_recv() {
                let Tell::Say { key, text, .. } = told else { continue };
                seen.arrived += usize::from(text.contains("I am back"));
                if silent && n < olds {
                    continue;
                }
                p.tell(Event::Began(Some(key.clone()))).await;
                p.words(&key, "Welcome back.").await;
                p.end(key, Why::Done).await;
            }
        }
        if began.elapsed() >= ms(900) && seen.line.is_empty() {
            seen.line = line(w, thing);
            // It may need longer than what somebody looks at.
            end = if seen.word.is_some() { end } else { ms(5_000) };
        }
        if !seen.line.is_empty() && seen.word.is_some() {
            break;
        }
    }
    seen.line = format!("{}. Then {:?}", seen.line, w.sent(item));
    seen
}

async fn talked(w: &mut Window, programs: &mut Programs, agent: &str) -> (ThingId, Program) {
    let thing = w.thread_with(pick_of(agent)).await;
    w.say(thing, "hello").await;
    let mut p = programs.next().await;
    p.answer("Hello.").await;
    w.ended(thing, 1).await;
    (thing, p)
}

/// Its program is still there after a night, and its lines to its maker are dead. Some never answer then. So another one opens
/// the same talk, and the message goes to that one alone.
#[tokio::test]
async fn after_a_sleep_the_message_goes_to_a_program_that_answers() {
    for (name, says_left) in SEVEN {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::with(name, NONE, says_left);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let (thing, mut old) = talked(&mut w, &mut programs, name).await;
        nova_store::AHEAD.fetch_add(8 * HOUR, Relaxed);
        let item = w.say(thing, "I am back").await;
        let mut p = programs.next().await;
        assert_eq!(p.resume, Some(format!("{name}-talk")));
        p.answer("Welcome back.").await;
        w.ended(thing, 2).await;
        assert_eq!((w.words(thing), w.sent(item)), (vec!["Hello.", "Welcome back."], Some(Sent::Taken)));
        // Nobody told the old one anything: see `Program::gone`.
        old.gone().await;
        // Awake since then: it stays, and gets the next one.
        w.say(thing, "and this").await;
        p.answer("That, too.").await;
        w.ended(thing, 3).await;
        assert!(programs.none(), "{name} began once more");
    }
}

/// A shut lid for a moment costs no start.
#[tokio::test]
async fn after_a_minute_of_sleep_its_program_goes_and_not_before() {
    for (slept, stays) in [(59_000, true), (61_000, false)] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        nova_store::AHEAD.fetch_add(slept, Relaxed);
        w.say(thing, "I am back").await;
        if !stays {
            p.gone().await;
            p = programs.next().await;
        }
        p.answer("Welcome back.").await;
        w.ended(thing, 2).await;
        assert!(programs.none(), "{slept}");
    }
}

/// What it left running would end with it, and that is worth more. On Windows it would be a server that the person looks at.
#[tokio::test]
async fn after_a_sleep_one_with_something_running_stays() {
    for says_left in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::with("a", NONE, says_left);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "serve it").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        let _runs = crate::alive::runs_for(thing, folder.path());
        let call = Call { tool: Tool::Run, target: "npm run dev".into(), state: CallState::Done, ..Call::default() };
        p.tell(Event::Call { part: "c".into(), call }).await;
        if says_left {
            p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
        }
        p.end(key, Why::Done).await;
        w.ended(thing, 1).await;
        nova_store::AHEAD.fetch_add(8 * HOUR, Relaxed);
        w.say(thing, "I am back").await;
        p.answer("It still runs.").await;
        w.ended(thing, 2).await;
        assert!(programs.none(), "another one began");
    }
}

/// A helper of its own runs within it, where the system sees nothing, and would end with it.
#[tokio::test]
async fn after_a_sleep_one_whose_own_helper_works_stays() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", NONE, false);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "count them").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let call = Call { tool: Tool::Agent, target: "Count".into(), behind: true, ..Call::default() };
    p.tell(Event::Call { part: "h".into(), call }).await;
    let begins = Event::Began(Some("Count all files here.".into()));
    p.tell(Event::Helper { part: "h".into(), event: Box::new(begins) }).await;
    w.until("a helper", |w| w.things.values().any(|it| it.from == Some(thing))).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    nova_store::AHEAD.fetch_add(8 * HOUR, Relaxed);
    w.say(thing, "I am back").await;
    p.answer("Keep the new check.").await;
    w.ended(thing, 2).await;
    assert!(programs.none(), "another one began");
}

/// One that says nothing, and nobody slept. For two minutes it said that it waits for the model.
#[tokio::test]
async fn one_that_does_not_answer_is_said_with_how_long_nova_waits() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits { start: ms(6_000), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    w.say(thing, "I am back").await;
    let Tell::Say { key, .. } = p.hear().await else { panic!("no message") };
    w.until("why it takes so long", |w| w.thing(thing).line == "No answer yet. Nova will wait 6 seconds").await;
    // It does after all.
    p.tell(Event::Began(Some(key.clone()))).await;
    w.until("the line is gone", |w| !w.thing(thing).line.contains("answer yet")).await;
    p.words(&key, "Here.").await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
}

/// How the row of one stands that waits for its plan.
fn stands_until(w: &Window, thing: ThingId, until: Ms) -> bool {
    let it = w.thing(thing);
    it.waits && it.limit == Some(AtLimit { until: Some(until) }) && it.line == "Waiting for the plan limit to reset"
}

/// The next message of a session meets the limit of its plan, and nothing came of it.
async fn refused(w: &mut Window, p: &mut Program, thing: ThingId, text: &str, until: Ms) -> ItemId {
    let item = w.say(thing, text).await;
    let key = p.begin().await;
    p.end(key, Why::Limit { until: Some(until) }).await;
    w.until("it waits, and says until when", |w| stands_until(w, thing, until)).await;
    assert_eq!(w.sent(item), Some(Sent::Waiting));
    item
}

fn no_message(p: &mut Program) -> bool {
    std::iter::from_fn(|| p.told.try_recv().ok()).all(|told| !matches!(told, Tell::Say { .. }))
}

/// Answers the next message, and gives its words.
async fn answers(p: &mut Program) -> String {
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("not a message") };
    p.tell(Event::Began(Some(key.clone()))).await;
    p.words(&key, "Here.").await;
    p.end(key, Why::Done).await;
    text
}

/// It waits for its plan out of sight, and its program goes meanwhile. The message stays, and so does one that is typed and
/// sent there later. Both go once, to one program that knows the talk.
#[tokio::test]
async fn what_waits_at_a_limit_stays_when_its_program_goes_out_of_sight() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { unseen: ms(300), spare: || true, tick: ms(1_000), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    let one = refused(&mut w, &mut p, thing, "I am back", until).await;
    w.send(Up::Close { thing });
    p.gone().await;
    w.look_at(thing).await;
    let workspace = w.thing(thing).workspace;
    w.send(Up::Soon(Some(Soon { thing, workspace, pick: pick_of("a") })));
    w.wait(300).await;
    let two = w.say(thing, "and this").await;
    w.wait(300).await;
    assert!(stands_until(&w, thing, until) && programs.none(), "nothing begins before the plan opens");
    assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::Waiting); 2]);
    nova_store::AHEAD.fetch_add(3 * HOUR, Relaxed);
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"));
    for text in ["I am back", "and this"] {
        assert!(answers(&mut p).await.ends_with(text));
    }
    w.ended(thing, 4).await;
    w.wait(300).await;
    assert!(programs.none() && no_message(&mut p));
}

/// It says until when, needs no press, and goes once: also when the computer slept over that time. One that is written
/// meanwhile goes after it.
#[tokio::test]
async fn at_a_limit_messages_wait_in_their_order_and_go_once_by_themselves() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    let one = refused(&mut w, &mut p, thing, "I am back", until).await;
    let two = w.say(thing, "and this").await;
    w.wait(500).await;
    assert!(stands_until(&w, thing, until) && w.decisions.is_empty() && programs.none());
    assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::Waiting); 2]);
    nova_store::AHEAD.fetch_add(3 * HOUR, Relaxed);
    // Its program slept as well.
    let mut p = programs.next().await;
    for text in ["I am back", "and this"] {
        assert!(answers(&mut p).await.ends_with(text));
    }
    w.ended(thing, 4).await;
    assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::Taken); 2]);
    assert!(!w.thing(thing).waits && w.thing(thing).limit.is_none() && w.decisions.is_empty());
    w.wait(300).await;
    assert!(programs.none() && no_message(&mut p));
}

/// Another session of the same plan knows it already, so its message is not refused first. What is taken back never goes, and
/// the one behind it does. Stop is the end of both.
#[tokio::test]
async fn what_waits_at_a_limit_can_be_taken_back_and_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let (other, mut q) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    let one = refused(&mut w, &mut p, thing, "I am back", until).await;
    let two = w.say(thing, "and this").await;
    let stopped = [w.say(other, "there").await, w.say(other, "and there").await];
    w.until("it knows of the limit", |w| stands_until(w, other, until)).await;
    w.ok(Act::Stop { thing: other }).await;
    w.until("it is over", |w| !w.busy(other)).await;
    assert_eq!(stopped.map(|it| w.sent(it)), [Some(Sent::NotSent); 2]);
    w.ok(Act::TakeBack { item: one }).await;
    w.wait(300).await;
    assert!(stands_until(&w, thing, until));
    nova_store::AHEAD.fetch_add(3 * HOUR, Relaxed);
    // Its program slept as well.
    let mut p = programs.next().await;
    assert!(answers(&mut p).await.ends_with("and this"));
    w.ended(thing, 3).await;
    assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::TakenBack), Some(Sent::Taken)]);
    // The last one is taken back: the row is as it was.
    let until = nova_store::now() + 3 * HOUR;
    let last = refused(&mut w, &mut p, thing, "once more", until).await;
    w.ok(Act::TakeBack { item: last }).await;
    w.until("nothing waits", |w| !w.busy(thing) && !w.thing(thing).waits).await;
    assert!(programs.none() && no_message(&mut q));
}

/// Its maker says another time, and then that there is room again, as with a new plan.
#[tokio::test]
async fn the_time_of_a_limit_can_move() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    refused(&mut w, &mut p, thing, "I am back", until).await;
    let says = |percent, until| {
        let span = health::Span { minutes: Some(300), model: String::new(), percent, until: Some(until) };
        Event::Used(vec![span], String::new())
    };
    p.tell(says(100, until + HOUR)).await;
    w.until("the other time", |w| stands_until(w, thing, until + HOUR)).await;
    p.tell(says(2, until + 5 * HOUR)).await;
    assert!(answers(&mut p).await.ends_with("I am back"));
    w.ended(thing, 3).await;
    assert!(programs.none());
}

/// The engine was started again meanwhile, and refused a second time it waits for the time that is said then.
#[tokio::test]
async fn what_waits_at_a_limit_waits_on_after_a_start_and_goes_once() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    let one = refused(&mut w, &mut p, thing, "I am back", until).await;
    let two = w.say(thing, "and this").await;
    let starts = w.starts.len();
    drop((host, p));
    let _host = Here::start(folder.path(), &[&a]);
    w.until("the host again", |w| w.starts.len() > starts).await;
    w.wait(500).await;
    assert!(stands_until(&w, thing, until) && programs.none());
    nova_store::AHEAD.fetch_add(3 * HOUR, Relaxed);
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"));
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("no message") };
    assert!(text.ends_with("I am back"), "{text}");
    p.tell(Event::Began(Some(key.clone()))).await;
    p.end(key, Why::Limit { until: Some(until + 9 * HOUR) }).await;
    w.until("the other time", |w| stands_until(w, thing, until + 9 * HOUR)).await;
    assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::Waiting); 2]);
    assert!(w.decisions.is_empty() && programs.none() && no_message(&mut p));
}

/// It can wait for days, and none of that is work: neither while it waits nor when it goes on.
#[tokio::test]
async fn what_waits_at_a_limit_is_at_rest_until_it_goes() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 50 * HOUR;
    refused(&mut w, &mut p, thing, "I am back", until).await;
    let times = w.thing(thing).times.clone();
    assert!(times.last.iter().all(|it| it.until.is_some()) && times.heard == 0, "{times:?}");
    nova_store::AHEAD.fetch_add(50 * HOUR, Relaxed);
    let mut p = programs.next().await;
    let key = p.begin().await;
    w.until("it works", |w| !w.thing(thing).waits).await;
    let times = w.thing(thing).times.clone();
    let works = times.last.last().filter(|it| it.until.is_none() && !it.waits);
    assert!(works.is_some_and(|it| nova_store::now() - it.from < MINUTE), "since it went: {times:?}");
    p.words(&key, "Here.").await;
    p.end(key, Why::Done).await;
    w.until("it is through", |w| !w.busy(thing)).await;
    let worked: Ms = w.thing(thing).times.hours.iter().map(|it| it.1).sum();
    assert!(worked < MINUTE, "{worked} ms");
}

/// After a start it is known how often the message that goes next was refused, and not that of the oldest one.
#[tokio::test]
async fn after_a_start_the_pause_is_that_of_the_message_that_goes_next() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + HOUR;
    let one = refused(&mut w, &mut p, thing, "I am back", until).await;
    let two = w.say(thing, "and this").await;
    w.ok(Act::Waiting { thing, does: DoWaiting::Order { items: vec![two, one] } }).await;
    // Its maker opens late: it is tried again after a minute, and after three more.
    for minutes in [60, 1] {
        drop(refused_again(&mut w, &mut programs, thing, minutes, Some(until)).await);
        w.until("it waits on", |w| stands_soon(w, thing, until)).await;
    }
    let starts = w.starts.len();
    drop(host);
    let _host = Here::start(folder.path(), &[&a]);
    w.until("the host again", |w| w.starts.len() > starts).await;
    w.wait(1_000).await;
    assert!(programs.none(), "it is not time yet");
    nova_store::AHEAD.fetch_add(3 * MINUTE + 1_500, Relaxed);
    assert!(answers(&mut programs.next().await).await.ends_with("and this"));
}

/// Its maker says so while something else works with that plan. Nobody waits for the time that was said before.
#[tokio::test]
async fn when_its_maker_says_that_there_is_room_again_it_goes_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (other, q) = talked(&mut w, &mut programs, "a").await;
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    let span = |percent| health::Span { minutes: Some(300), model: String::new(), percent, until: Some(until) };
    q.tell(Event::Used(vec![span(100)], String::new())).await;
    refused(&mut w, &mut p, thing, "I am back", until).await;
    // The loop has looked, and rests.
    w.wait(300).await;
    assert!(!w.busy(other));
    let since = Instant::now();
    q.tell(Event::Used(vec![span(4)], String::new())).await;
    assert!(answers(&mut p).await.ends_with("I am back"));
    assert!(since.elapsed() < ms(1_500), "{:?}", since.elapsed());
}

/// Another model has a plan of its own, and the person can say that it goes all the same.
#[tokio::test]
async fn what_waits_at_a_limit_goes_at_once_with_another_model_or_by_hand() {
    #[derive(Debug, PartialEq)]
    enum How {
        Picked,
        Said,
        Switched,
        Now,
    }
    for how in [How::Picked, How::Said, How::Switched, How::Now] {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let _host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        let until = nova_store::now() + 3 * HOUR;
        let item = refused(&mut w, &mut p, thing, "I am back", until).await;
        let pick = pick_of("b");
        let began = Instant::now();
        match how {
            How::Picked => w.ok(Act::Pick { id: thing, pick }).await,
            How::Said => _ = w.say_to(thing, "with this one", "b").await,
            How::Switched => w.ok(Act::Switch { thing, pick }).await,
            How::Now => w.ok(Act::SendNow { item }).await,
        }
        let mut one = if how == How::Now { p } else { others.next().await };
        let Tell::Say { key, text, .. } = one.hear().await else { panic!("{how:?}: no message") };
        assert!(text.ends_with("I am back") && began.elapsed() < ms(2_000), "{how:?}: {text} {:?}", began.elapsed());
        one.tell(Event::Began(Some(key.clone()))).await;
        w.until("it waits no more", |w| !w.thing(thing).waits && w.thing(thing).limit.is_none()).await;
        one.words(&key, "Here.").await;
        one.end(key, Why::Done).await;
        if how == How::Said {
            one.answer("That, too.").await;
        }
        w.until("it is through", |w| !w.busy(thing)).await;
        assert_eq!(w.sent(item), Some(Sent::Taken), "{how:?}");
        assert!(programs.none() && others.none(), "{how:?}");
    }
}

/// Each of the seven takes over what waits for the plan of another one, and hears what was said there.
#[tokio::test]
async fn each_of_the_seven_goes_on_with_what_waits_for_the_plan_of_another_one() {
    for (at, (name, says_left)) in SEVEN.into_iter().enumerate() {
        let (from, from_left) = SEVEN[(at + 1) % SEVEN.len()];
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::with(from, NONE, from_left);
        let (b, mut others) = Puppet::with(name, NONE, says_left);
        let _host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, from).await;
        let item = refused(&mut w, &mut p, thing, "I am back", nova_store::now() + 3 * HOUR).await;
        w.ok(Act::Switch { thing, pick: pick_of(name) }).await;
        let mut q = others.next().await;
        assert!(q.about.contains("Person: "), "{name}: {}", q.about);
        assert!(answers(&mut q).await.ends_with("I am back"));
        w.until("it is through", |w| !w.busy(thing)).await;
        let speaks = w.all(thing).filter(|it| matches!(&it.body, Body::Speaks(who) if who.agent == name)).count();
        assert_eq!((w.sent(item), speaks), (Some(Sent::Taken), 1), "{name}");
        assert!(programs.none() && others.none() && no_message(&mut p) && no_message(&mut q), "{name}: twice");
    }
}

/// Another agent was to have what waits for this plan, and cannot begin or has no plan left either. All of it waits again where
/// it waited, one line says why, and it goes once when the first plan opens.
#[tokio::test]
async fn what_another_one_cannot_begin_waits_again_for_the_first_plan() {
    for starts in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        b.broken.store(!starts, Relaxed);
        let limits = Limits { tick: ms(300), ..Limits::default() };
        let _host = Here::with(folder.path(), &[&a, &b], limits);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        let until = nova_store::now() + 3 * HOUR;
        let one = refused(&mut w, &mut p, thing, "I am back", until).await;
        let two = w.say(thing, "and this").await;
        let ends = w.ends(thing).len();
        w.ok(Act::Switch { thing, pick: pick_of("b") }).await;
        let why = if starts {
            let mut q = others.next().await;
            let key = q.begin().await;
            q.end(key, Why::Limit { until: Some(until + HOUR) }).await;
            "b has also reached its limit."
        } else {
            "b couldn't start. Not signed in."
        };
        w.until("why", |w| w.notes(thing) == [why]).await;
        w.until("it waits again, and says until when", |w| stands_until(w, thing, until)).await;
        w.wait(600).await;
        assert!(stands_until(&w, thing, until), "{:?}", w.thing(thing));
        assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::Waiting); 2], "nothing is gone");
        assert_eq!(w.thing(thing).kind, Kind::Thread { pick: Some(pick_of("a")) });
        assert_eq!((w.notes(thing).len(), w.decisions.len()), (1, 0), "one line, and nothing is asked");
        assert!(programs.none(), "nobody asked the first one before its hour");
        assert!(w.ends(thing).len() <= ends + 1);
        // Pressed once more it is as before the first press.
        b.broken.store(true, Relaxed);
        w.ok(Act::Switch { thing, pick: pick_of("b") }).await;
        w.until("why once more", |w| w.notes(thing).len() == 2 && stands_until(w, thing, until)).await;
        assert!(programs.none(), "and not after the second press either");
        nova_store::AHEAD.fetch_add(3 * HOUR, Relaxed);
        // Its program went when the other one was to begin, and the talk is there still.
        let mut p = programs.next().await;
        assert_eq!(p.resume.as_deref(), Some("a-talk"));
        for text in ["I am back", "and this"] {
            assert!(answers(&mut p).await.ends_with(text));
        }
        w.until("it is through", |w| !w.busy(thing)).await;
        assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::Taken); 2]);
        assert!(programs.none() && no_message(&mut p));
        assert!(!w.all(thing).any(|it| matches!(it.body, Body::Speaks(_))), "nobody else said a word");
    }
}

/// The new one has it and says something. From then on it is its own, also when it fails right after that, and nothing goes
/// back by itself when the first plan opens.
#[tokio::test]
async fn what_another_one_has_begun_stays_with_it_when_the_first_plan_opens() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = Here::with(folder.path(), &[&a, &b], Limits { tick: ms(300), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    let item = refused(&mut w, &mut p, thing, "I am back", until).await;
    w.ok(Act::Switch { thing, pick: pick_of("b") }).await;
    let mut q = others.next().await;
    assert!(q.about.contains("Person: "), "the talk goes along: {}", q.about);
    let key = q.begin().await;
    q.words(&key, "Welcome.").await;
    q.end(key, Why::Failed("The line broke".into())).await;
    w.until("the end", |w| !w.busy(thing)).await;
    assert_eq!((w.sent(item), w.thing(thing).limit), (Some(Sent::Taken), None));
    nova_store::AHEAD.fetch_add(3 * HOUR, Relaxed);
    w.wait(800).await;
    assert_eq!(w.thing(thing).kind, Kind::Thread { pick: Some(pick_of("b")) });
    assert!(programs.none() && others.none());
}

fn each_time(from: &str, to: Option<&str>) -> Act {
    Act::Account(DoAccount::Then { agent: from.into(), to: to.map(pick_of) })
}

/// The person chose it once. From then on what meets the limit goes on with the other one by itself, once, and the talk says
/// so in one line. It stays there when the first plan opens, a new session begins with the usual agent then, and once it is
/// taken back everything waits as before.
#[tokio::test]
async fn each_time_a_plan_is_used_up_the_chosen_one_goes_on_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = Here::with(folder.path(), &[&a, &b], Limits { tick: ms(300), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    w.ok(each_time("a", Some("b"))).await;
    let until = nova_store::now() + 3 * HOUR;
    let one = w.say(thing, "I am back").await;
    let key = p.begin().await;
    p.end(key, Why::Limit { until: Some(until) }).await;
    let mut q = others.next().await;
    assert!(q.about.contains("Person: hello"), "the talk goes along: {}", q.about);
    assert!(answers(&mut q).await.ends_with("I am back"));
    w.until("it is through", |w| !w.busy(thing)).await;
    assert_eq!((w.sent(one), w.thing(thing).limit), (Some(Sent::Taken), None));
    assert_eq!(w.notes(thing), ["a reached its plan limit. b continues."]);
    assert!(!w.all(thing).any(|it| matches!(it.body, Body::Speaks(_))), "one line says it");
    // What is written while everybody knows that it is used up does not even try the first one.
    let new = w.thread_with(pick_of("a")).await;
    let two = w.say(new, "a new one").await;
    let mut r = others.next().await;
    assert!(answers(&mut r).await.ends_with("a new one"));
    w.until("that is through", |w| !w.busy(new)).await;
    assert_eq!((w.sent(two), w.notes(new)), (Some(Sent::Taken), vec!["a reached its plan limit. b continues."]));
    // The first plan is open again.
    nova_store::AHEAD.fetch_add(3 * HOUR + 1, Relaxed);
    w.wait(700).await;
    assert_eq!(w.thing(thing).kind, Kind::Thread { pick: Some(pick_of("b")) }, "nothing goes back by itself");
    assert!(programs.none() && others.none() && [&mut p, &mut q, &mut r].into_iter().all(no_message));
    let (usual, mut p) = talked(&mut w, &mut programs, "a").await;
    w.ok(each_time("a", None)).await;
    let until = nova_store::now() + 3 * HOUR;
    refused(&mut w, &mut p, usual, "and now", until).await;
    w.wait(500).await;
    assert!(stands_until(&w, usual, until) && others.none() && w.notes(usual).is_empty());
}

/// Each of the two is the way out of the other. When both are used up, or the other one cannot begin, everything waits for its
/// own plan as it does without that, and nobody is asked twice.
#[tokio::test]
async fn when_the_chosen_one_has_nothing_left_either_all_waits_and_nothing_goes_round() {
    for starts in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        b.broken.store(!starts, Relaxed);
        let _host = Here::with(folder.path(), &[&a, &b], Limits { tick: ms(300), ..Limits::default() });
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        w.ok(each_time("a", Some("b"))).await;
        w.ok(each_time("b", Some("a"))).await;
        let until = nova_store::now() + 3 * HOUR;
        let item = w.say(thing, "I am back").await;
        let key = p.begin().await;
        p.end(key, Why::Limit { until: Some(until) }).await;
        let why = if starts {
            let mut q = others.next().await;
            let key = q.begin().await;
            q.end(key, Why::Limit { until: Some(until + HOUR) }).await;
            "b has also reached its limit."
        } else {
            "b couldn't start. Not signed in."
        };
        w.until("why", |w| w.notes(thing) == [why]).await;
        w.until("it waits", |w| stands_until(w, thing, until)).await;
        w.wait(900).await;
        assert!(stands_until(&w, thing, until) && w.notes(thing) == [why], "{:?}", w.notes(thing));
        assert!(programs.none() && others.none(), "it goes round");
        assert_eq!(w.sent(item), Some(Sent::Waiting));
        // A second session, now that both are known to be used up, has no line of its own for that.
        if starts {
            let new = w.thread_with(pick_of("a")).await;
            w.say(new, "a new one").await;
            w.until("that waits too", |w| stands_until(w, new, until)).await;
            w.wait(500).await;
            assert!(stands_until(&w, new, until) && w.notes(new).is_empty() && others.none());
            w.ok(Act::Stop { thing: new }).await;
        }
        nova_store::AHEAD.fetch_add(3 * HOUR, Relaxed);
        // Its program went when the other one was to begin.
        let mut p = programs.next().await;
        assert!(answers(&mut p).await.ends_with("I am back"));
        w.until("it is through", |w| !w.busy(thing)).await;
        assert_eq!(w.sent(item), Some(Sent::Taken));
        assert!(programs.none() && others.none());
    }
}

/// What waits already when the person chooses it goes too. Also when the engine ended in between.
#[tokio::test]
async fn what_waits_already_goes_on_with_the_one_that_is_chosen_then() {
    for ended in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let ((a, mut programs), (b, mut others)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
        let mut host = Here::start(folder.path(), &[&a, &b]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        let until = nova_store::now() + 3 * HOUR;
        let item = refused(&mut w, &mut p, thing, "I am back", until).await;
        if ended {
            let starts = w.starts.len();
            drop((host, p));
            host = Here::start(folder.path(), &[&a, &b]);
            w.until("the host again", |w| w.starts.len() > starts).await;
            assert!(stands_until(&w, thing, until) && programs.none());
        }
        w.ok(each_time("a", Some("b"))).await;
        let mut q = others.next().await;
        assert!(answers(&mut q).await.ends_with("I am back"));
        w.until("it is through", |w| !w.busy(thing)).await;
        assert_eq!((w.sent(item), w.notes(thing)), (Some(Sent::Taken), vec!["a reached its plan limit. b continues."]));
        assert!(programs.none() && others.none());
        drop(host);
    }
}

/// Only the one that was pressed goes. When that comes through, there is room for the other as well.
#[tokio::test]
async fn of_two_that_wait_at_a_limit_the_one_that_was_pressed_goes_first() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    refused(&mut w, &mut p, thing, "I am back", until).await;
    let item = w.say(thing, "and this").await;
    w.ok(Act::SendNow { item }).await;
    // It is refused as well: both wait.
    let key = p.begin().await;
    p.end(key, Why::Limit { until: Some(until) }).await;
    let both = |w: &Window| w.ends(thing).len() == 3 && w.sent(item) == Some(Sent::Waiting);
    w.until("both wait", |w| both(w) && stands_until(w, thing, until)).await;
    w.ok(Act::SendNow { item }).await;
    for text in ["and this", "I am back"] {
        assert!(answers(&mut p).await.ends_with(text));
    }
    w.until("it is through", |w| !w.busy(thing)).await;
    assert!(programs.none() && w.decisions.is_empty());
}

/// An agent wakes by itself while a message waits for its plan, say because a command has ended. However that turn ends, the
/// message waits on, and Stop stops the turn.
#[tokio::test]
async fn a_turn_of_its_own_takes_nothing_from_what_waits_at_a_limit() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    let item = refused(&mut w, &mut p, thing, "I am back", until).await;
    let ends = [Why::Limit { until: Some(until) }, Why::Failed("The line broke".into())];
    for (n, why) in ends.into_iter().enumerate() {
        p.tell(Event::Began(None)).await;
        p.words("o", "It has ended.").await;
        w.until("it works", |w| w.busy(thing) && !w.thing(thing).waits).await;
        p.tell(Event::Ended(None, why)).await;
        w.until("the end of its own turn", |w| w.ends(thing).len() == 3 + n).await;
        w.until("the message waits on", |w| stands_until(w, thing, until)).await;
        assert_eq!((w.sent(item), w.decisions.len()), (Some(Sent::Waiting), 0));
    }
    p.tell(Event::Began(None)).await;
    p.words("o", "And another.").await;
    w.until("it works", |w| w.busy(thing) && !w.thing(thing).waits).await;
    w.ok(Act::Stop { thing }).await;
    while !matches!(p.hear().await, Tell::Stop) {}
    p.tell(Event::Ended(None, Why::Stopped)).await;
    w.until("it rests", |w| !w.busy(thing)).await;
    assert_eq!(w.sent(item), Some(Sent::NotSent));
}

/// Its program dies meanwhile, with something that it left running.
#[tokio::test]
async fn what_waits_at_a_limit_goes_also_when_its_program_died() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    p.tell(Event::Left(1, vec!["npm run dev".into()])).await;
    w.until("it runs on", |w| w.thing(thing).background.is_some()).await;
    let until = nova_store::now() + 3 * HOUR;
    let item = refused(&mut w, &mut p, thing, "I am back", until).await;
    p.tell(Event::Gone(Why::CutOff)).await;
    drop(p);
    w.until("nothing runs on", |w| w.thing(thing).background.is_none()).await;
    w.wait(300).await;
    assert!(stands_until(&w, thing, until), "{:?}", w.thing(thing));
    nova_store::AHEAD.fetch_add(3 * HOUR, Relaxed);
    let mut p = programs.next().await;
    assert!(answers(&mut p).await.ends_with("I am back"));
    w.until("it is through", |w| !w.busy(thing)).await;
    assert_eq!(w.sent(item), Some(Sent::Taken));
}

/// The one that was pressed says a word before it is refused, so a card would ask for it. The other one has its own time.
#[tokio::test]
async fn one_that_was_pressed_at_a_limit_takes_nothing_from_the_other() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 3 * HOUR;
    let one = refused(&mut w, &mut p, thing, "I am back", until).await;
    let two = w.say(thing, "and this").await;
    w.ok(Act::SendNow { item: two }).await;
    let key = p.begin().await;
    p.words(&key, "I begin").await;
    p.end(key, Why::Limit { until: Some(until) }).await;
    w.until("its end", |w| w.ends(thing).len() == 3).await;
    w.until("the other one waits", |w| stands_until(w, thing, until)).await;
    assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::Waiting), Some(Sent::Taken)]);
}

/// The week is nearly used up, and that is not the limit that was met. And a new plan is heard of after a start as well.
#[tokio::test]
async fn a_limit_ends_when_that_very_one_is_over() {
    for again in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        let other = w.thread_with(Pick { model: Some("other".into()), ..pick_of("a") }).await;
        let until = nova_store::now() + 3 * HOUR;
        let says = |hours| {
            let span = |minutes, percent, until| health::Span {
                minutes: Some(minutes),
                model: String::new(),
                percent,
                until: Some(until),
            };
            Event::Used(vec![span(300, hours, until), span(10_080, 96, until + 90 * HOUR)], String::new())
        };
        p.tell(says(100)).await;
        refused(&mut w, &mut p, thing, "I am back", until).await;
        let host = if again {
            let starts = w.starts.len();
            drop((host, p));
            let host = Here::start(folder.path(), &[&a]);
            w.until("the host again", |w| w.starts.len() > starts).await;
            host
        } else {
            host
        };
        w.say(other, "go").await;
        let mut q = programs.next().await;
        let _key = q.begin().await;
        q.tell(says(100)).await;
        w.wait(5_500).await;
        assert!(stands_until(&w, thing, until), "{:?}", w.thing(thing).limit);
        q.tell(says(2)).await;
        w.until("it goes", |w| w.busy(thing) && !w.thing(thing).waits).await;
        drop(host);
    }
}

const MINUTE: Ms = 60_000;

/// How the row of one stands whose plan was to be open by now.
fn stands_soon(w: &Window, thing: ThingId, until: Ms) -> bool {
    until - nova_store::now() < MINUTE && stands_until(w, thing, until)
}

/// So many minutes later the message goes out, and the maker refuses it. Gives the program that had it.
async fn refused_again(
    w: &mut Window,
    programs: &mut Programs,
    thing: ThingId,
    minutes: Ms,
    until: Option<Ms>,
) -> Program {
    let ends = w.ends(thing).len();
    // Its program slept as well.
    nova_store::AHEAD.fetch_add(minutes * MINUTE + 1_500, Relaxed);
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.end(key, Why::Limit { until }).await;
    w.until("refused", |w| w.ends(thing).len() > ends).await;
    p
}

/// The lines of the talk that say that a limit was reached.
fn limits_said(w: &Window, thing: ThingId) -> usize {
    let is = |it: &&Item| matches!(&it.body, Body::Ended(end) if matches!(end.why, Why::Limit { .. }) && end.goes_on.is_none());
    w.all(thing).filter(is).count()
}

/// The clock here is two minutes ahead, or the maker opens ten minutes late: refused at the said time it is tried again
/// after 1, 3 and 10 minutes. Whoever went to bed has the answer in the morning.
#[tokio::test]
async fn a_plan_that_opens_late_is_tried_again_until_it_is_open() {
    for late in [2, 10] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        let until = nova_store::now() + HOUR;
        let item = refused(&mut w, &mut p, thing, "I am back", until).await;
        let (mut passed, mut wait) = (0, 60);
        for next in [1, 3, 10, 30] {
            let _p = refused_again(&mut w, &mut programs, thing, wait, Some(until)).await;
            w.until("it waits on", |w| stands_soon(w, thing, until)).await;
            assert_eq!((w.sent(item), limits_said(&w, thing)), (Some(Sent::Waiting), 1), "{next}");
            assert!(w.decisions.is_empty());
            // Not before.
            nova_store::AHEAD.fetch_add(MINUTE / 2, Relaxed);
            w.wait(5_500).await;
            assert!(programs.none(), "before {next} minutes");
            nova_store::AHEAD.fetch_sub(MINUTE / 2, Relaxed);
            (passed, wait) = (passed + next, next);
            if passed >= late {
                break;
            }
        }
        nova_store::AHEAD.fetch_add(wait * MINUTE, Relaxed);
        assert!(answers(&mut programs.next().await).await.ends_with("I am back"));
        w.until("it is taken", |w| w.sent(item) == Some(Sent::Taken) && !w.thing(thing).waits).await;
        assert!(w.decisions.is_empty() && w.thing(thing).limit.is_none());
    }
}

/// A limit by the minute that somebody else uses up: its maker says each time that it opens in a few minutes. Nova asks less
/// and less often, and after three hours the person decides.
async fn opens_in_a_moment_each_time(said: Ms, pauses: &[Ms]) {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + said * MINUTE;
    let item = refused(&mut w, &mut p, thing, "I am back", until).await;
    let mut wait = said;
    for next in pauses {
        let until = nova_store::now() + (wait + said) * MINUTE;
        let _p = refused_again(&mut w, &mut programs, thing, wait, Some(until)).await;
        w.until("it waits on", |w| stands_until(w, thing, until)).await;
        assert_eq!((w.sent(item), limits_said(&w, thing)), (Some(Sent::Waiting), 1), "{next}");
        if *next > said {
            // The said time is over, and it still waits.
            nova_store::AHEAD.fetch_add(next * MINUTE - MINUTE / 2, Relaxed);
            w.wait(5_500).await;
            assert!(programs.none(), "before {next} minutes");
            nova_store::AHEAD.fetch_sub(next * MINUTE - MINUTE / 2, Relaxed);
        }
        wait = *next;
    }
    let until = nova_store::now() + (wait + said) * MINUTE;
    let _p = refused_again(&mut w, &mut programs, thing, wait, Some(until)).await;
    w.until("the card", |w| w.decisions.len() == 1).await;
    assert_eq!((w.sent(item), w.thing(thing).waits, limits_said(&w, thing)), (Some(Sent::NotSent), false, 1));
    assert!(programs.none());
}

#[tokio::test]
async fn a_plan_that_opens_in_two_minutes_each_time_is_not_asked_for_ever() {
    opens_in_a_moment_each_time(2, &[2, 3, 10, 30, 30, 30, 30, 30]).await;
}

#[tokio::test]
async fn a_plan_that_opens_in_twenty_minutes_each_time_is_not_asked_for_ever() {
    opens_in_a_moment_each_time(20, &[20, 20, 20, 30, 30, 30]).await;
}

/// The five hours are over, and the week is used up: it waits for that as it did the first time, also for days.
#[tokio::test]
async fn after_five_hours_comes_the_week_and_the_message_waits_for_that_too() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + 5 * HOUR;
    let item = refused(&mut w, &mut p, thing, "I am back", until).await;
    let week = until + 100 * HOUR;
    let _p = refused_again(&mut w, &mut programs, thing, 5 * 60, Some(week)).await;
    w.until("the other time", |w| stands_until(w, thing, week)).await;
    nova_store::AHEAD.fetch_add(90 * HOUR, Relaxed);
    w.wait(5_500).await;
    assert!(programs.none() && w.decisions.is_empty() && w.sent(item) == Some(Sent::Waiting));
    nova_store::AHEAD.fetch_add(10 * HOUR, Relaxed);
    assert!(answers(&mut programs.next().await).await.ends_with("I am back"));
    w.until("it is taken", |w| w.sent(item) == Some(Sent::Taken) && !w.thing(thing).waits).await;
}

/// Refused twice the first one still goes first, also over a new start of the engine.
#[tokio::test]
async fn nothing_goes_past_a_message_that_was_refused_twice() {
    for again in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let mut host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        let until = nova_store::now() + HOUR;
        let one = refused(&mut w, &mut p, thing, "I am back", until).await;
        let two = w.say(thing, "and this").await;
        let mut old = refused_again(&mut w, &mut programs, thing, 60, Some(until)).await;
        w.until("both wait", |w| stands_soon(w, thing, until)).await;
        if again {
            let starts = w.starts.len();
            drop((host, old));
            host = Here::start(folder.path(), &[&a]);
            w.until("the host again", |w| w.starts.len() > starts).await;
        } else {
            assert!(no_message(&mut old));
        }
        w.wait(1_000).await;
        assert!(programs.none() && stands_soon(&w, thing, until));
        assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::Waiting); 2]);
        nova_store::AHEAD.fetch_add(MINUTE + 1_500, Relaxed);
        let mut p = programs.next().await;
        for text in ["I am back", "and this"] {
            assert!(answers(&mut p).await.ends_with(text));
        }
        w.until("both are taken", |w| [one, two].iter().all(|it| w.sent(*it) == Some(Sent::Taken))).await;
        assert!(w.decisions.is_empty());
        drop(host);
    }
}

/// After three hours, or when nobody says a time any more, the person decides. Each message says in its place that it did not
/// go, and one press sends all of them, in their order.
#[tokio::test]
async fn a_message_for_which_nobody_waits_any_more_says_that_it_was_not_sent() {
    for time in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        let until = nova_store::now() + HOUR;
        let one = refused(&mut w, &mut p, thing, "I am back", until).await;
        let two = w.say(thing, "and this").await;
        let mut p = if time {
            let _p = refused_again(&mut w, &mut programs, thing, 60, Some(until)).await;
            w.until("it waits on", |w| stands_soon(w, thing, until)).await;
            refused_again(&mut w, &mut programs, thing, 3 * 60, Some(until)).await
        } else {
            refused_again(&mut w, &mut programs, thing, 60, None).await
        };
        w.until("the card", |w| w.decisions.len() == 1).await;
        assert_eq!([one, two].map(|it| w.sent(it)), [Some(Sent::NotSent); 2]);
        assert_eq!((w.thing(thing).mark, w.thing(thing).waits, limits_said(&w, thing)), (Mark::Stopped, false, 1));
        assert!(programs.none());
        let card = &w.decisions[0];
        assert_eq!((card.choices[0].label.as_str(), card.until), ("Send it again", None));
        let press = card.press(0).unwrap();
        w.ok(press).await;
        for text in ["I am back", "and this"] {
            assert!(answers(&mut p).await.ends_with(text));
        }
        w.until("both are taken", |w| [one, two].iter().all(|it| w.sent(*it) == Some(Sent::Taken))).await;
    }
}

/// Nobody knows better than a try whether it is open. So what a person writes elsewhere meanwhile goes at once, and when that
/// is answered nobody waits any longer.
#[tokio::test]
async fn while_a_plan_opens_late_a_new_message_tries_it_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
    let until = nova_store::now() + HOUR;
    refused(&mut w, &mut p, thing, "I am back", until).await;
    let mut p = refused_again(&mut w, &mut programs, thing, 60, Some(until)).await;
    w.until("it waits on", |w| stands_soon(w, thing, until)).await;
    let other = w.thread_with(pick_of("a")).await;
    w.say(other, "are you there").await;
    assert!(answers(&mut programs.next().await).await.ends_with("are you there"));
    assert!(answers(&mut p).await.ends_with("I am back"));
}

/// Then nobody knows when, or something was done already that would be done twice: the person decides, as before.
#[tokio::test]
async fn at_a_limit_without_a_time_or_in_the_middle_of_the_work_a_card_asks() {
    for (time, words) in [(false, false), (true, true)] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, "a").await;
        let item = w.say(thing, "I am back").await;
        let behind = w.say(thing, "and this").await;
        let key = p.begin().await;
        if words {
            p.words(&key, "I began with").await;
        }
        p.end(key, Why::Limit { until: time.then(|| nova_store::now() + HOUR) }).await;
        w.until("the card", |w| w.decisions.len() == 1).await;
        assert_eq!((w.thing(thing).mark, w.thing(thing).waits), (Mark::Stopped, false));
        assert_eq!([item, behind].map(|it| w.sent(it)), [Some(Sent::Taken), Some(Sent::NotSent)]);
        assert!(no_message(&mut p));
    }
}

/// Renewed or started again, the engine cuts a turn off. What waited behind it was never sent, and nobody has to press.
#[tokio::test]
async fn what_waited_when_the_engine_ended_goes_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "say Begun\nwait").await;
    w.until("it works", |w| w.words(thing) == ["Begun"]).await;
    let all = [w.say(thing, "say I am back").await, w.say(thing, "say and this").await];
    host.kill_and_start();
    // First what was cut off goes on, as that was written before them.
    w.ended(thing, 4).await;
    assert_eq!(w.ends(thing), [Why::CutOff, Why::Done, Why::Done, Why::Done]);
    assert_eq!(w.words(thing), ["Begun", "I went on", "I am back", "and this"]);
    assert_eq!(all.map(|it| w.sent(it)), [Some(Sent::Taken); 2]);
    assert_eq!((arrived(folder.path()), times_told(folder.path(), "say and this")), (1, 1));
    w.until("nobody has to help", |w| w.decisions.iter().all(|it| it.state != Decided::Open)).await;
}

/// Case 1: its program went because it had nothing to do.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_one_that_was_let_go() {
    for (name, says_left) in SEVEN {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::with(name, NONE, says_left);
        let _host = Here::with(folder.path(), &[&a], Limits { idle: ms(200), wakes: ms(100), ..Limits::default() });
        let mut w = Window::open(folder.path());
        let (thing, mut p) = talked(&mut w, &mut programs, name).await;
        p.gone().await;
        writes(&mut w, thing, &mut programs, None, false).await.row(&format!("1 {name}"));
    }
}

/// Case 2: the message comes in the moment in which it goes.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_the_moment_in_which_it_goes() {
    for (name, says_left) in [("claude", true), ("codex", false)] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::with(name, NONE, says_left);
        let idle = ms(60);
        let _host = Here::with(folder.path(), &[&a], Limits { idle, wakes: ms(30), ..Limits::default() });
        let mut w = Window::open(folder.path());
        let (mut arrived, mut began, mut slowest) = ([0; 3], 0, NONE);
        for round in 0..60 {
            let (thing, p) = talked(&mut w, &mut programs, name).await;
            w.wait(50 + round % 30).await;
            let seen = writes(&mut w, thing, &mut programs, Some(p), false).await;
            arrived[seen.arrived.min(2)] += 1;
            began += seen.programs;
            slowest = slowest.max(seen.word.unwrap_or(ms(5_000)));
        }
        println!("| 2 {name} | never, once, twice: {arrived:?} | slowest {slowest:?} | {began} began | | |");
    }
}

/// Case 3: the computer slept for a night, and the program is still there. It never answers any more.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_one_that_slept() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits { start: ms(3_000), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let (thing, p) = talked(&mut w, &mut programs, "a").await;
    nova_store::AHEAD.store(8 * HOUR, Relaxed);
    writes(&mut w, thing, &mut programs, Some(p), true).await.row("3 slept, start is 3 s here and 120 s for people");
    println!("| | ends {:?} |", w.ends(thing));
}

/// Case 4: the maker has forgotten the talk.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_one_that_was_forgotten() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick("lost")).await;
    w.say(thing, "say Hello").await;
    w.ended(thing, 1).await;
    let starts = w.starts.len();
    host.kill_and_start();
    w.until("the host again", |w| w.starts.len() > starts).await;
    let began = Instant::now();
    let item = w.say(thing, "say I am back").await;
    w.wait(1_000).await;
    let began_anew = told(folder.path()).iter().filter(|it| it.starts_with("start lost")).count() - 1;
    println!(
        "| 4 | {} | {:?} | began {began_anew} | arrived {} | {:?} | {:?} |",
        line(&w, thing),
        w.sent(item),
        arrived(folder.path()),
        w.notes(thing),
        began.elapsed()
    );
}

/// Case 7: the computer of the talk is away while one writes. The way there is the one between two computers, too.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_a_computer_that_was_away() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "say Hello").await;
    w.ended(thing, 1).await;
    host.kill();
    w.send(Up::Do(Do { id: ActId::new(), act: say(thing, "say I am back").1 }));
    w.wait(3_000).await;
    host.start_again();
    let began = Instant::now();
    w.until("it goes", |w| w.words(thing).len() == 2).await;
    println!("| 7 | a word {:?} after it is back | arrived {} |", began.elapsed(), arrived(folder.path()));
}

/// Case 5: at its limit. `writes` twice, for the message that meets it and for one that comes later.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_one_at_its_limit() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let one = w.say(thing, "limit 90").await;
    w.until("the limit", |w| w.thing(thing).limit.is_some()).await;
    let began = Instant::now();
    println!("| 5 the one that meets it | {} | {:?} |", line(&w, thing), w.sent(one));
    let two = w.say(thing, "say I am back").await;
    println!("| 5 its sign | {:?} |", began.elapsed());
    w.wait(1_000).await;
    println!("| 5 one written at it | {} | {:?} | {} |", line(&w, thing), w.sent(two), arrived(folder.path()));
    let starts = w.starts.len();
    host.kill_and_start();
    w.until("the host again", |w| w.starts.len() > starts).await;
    w.wait(1_000).await;
    println!("| 5 after a restart | {} | {:?} | {} |", line(&w, thing), w.sent(two), arrived(folder.path()));
}

fn arrived(folder: &Path) -> usize {
    times_told(folder, "say I am back")
}

/// Case 6: the engine ends while a message waits behind a turn.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_one_that_waited_when_the_engine_ended() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "say Begun\nwait").await;
    w.until("it works", |w| w.words(thing) == ["Begun"]).await;
    let two = w.say(thing, "say I am back").await;
    let starts = w.starts.len();
    host.kill_and_start();
    let began = Instant::now();
    w.until("the host again", |w| w.starts.len() > starts).await;
    w.wait(2_000).await;
    let (sent, line) = (w.sent(two), line(&w, thing));
    println!("| 6 | {sent:?} after {:?} | {line} | arrived {} |", began.elapsed(), arrived(folder.path()));
}

/// Case 8: two windows write at once.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_two_windows() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let (mut w, mut other) = (Window::open(folder.path()), Window::open(folder.path()));
    let thing = w.thread().await;
    w.say(thing, "say Hello").await;
    w.ended(thing, 1).await;
    other.look_at(thing).await;
    for n in 0..20 {
        for (from, it) in [("one", &w), ("two", &other)] {
            it.send(Up::Do(Do { id: ActId::new(), act: say(thing, &format!("say {from} {n}.")).1 }));
        }
        w.wait(n % 7).await;
    }
    w.until("all of it", |w| w.words(thing).len() == 41 && !w.busy(thing)).await;
    let times = |from: &str, n: u64| times_told(folder.path(), &format!("say {from} {n}."));
    let once = (0..20).all(|n| times("one", n) == 1 && times("two", n) == 1);
    println!("| 8 | 40 messages of two windows | each once: {once} | {} turns |", w.ends(thing).len());
}

/// Case 9: 20,000 rows, and nobody opened it for a week. By hand in another engine each time.
#[tokio::test]
#[ignore = "a measurement"]
async fn numbers_of_a_long_talk() {
    for rows in [100, 20_000] {
        let folder = tempfile::tempdir().unwrap();
        let thing = crate::big::talk_of(folder.path(), rows);
        let _host = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        w.until("the list", |w| w.things.contains_key(&thing)).await;
        let began = Instant::now();
        w.look_at(thing).await;
        let open = began.elapsed();
        let (began, words) = (Instant::now(), w.words(thing).len());
        let (item, act) = say(thing, "say I am back");
        w.send(Up::Do(Do { id: ActId::new(), act }));
        w.until("a sign", |w| w.sent(item).is_some() && w.busy(thing)).await;
        let sign = began.elapsed();
        w.until("a word", |w| w.words(thing).len() > words).await;
        println!(
            "| 9 {rows} rows | open {open:?} | sign {sign:?} | word {:?} | {} |",
            began.elapsed(),
            arrived(folder.path())
        );
    }
}
