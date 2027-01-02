//! A press on Stop ends the work that the person saw, however late it arrives, and nothing that began after it.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::Tell;
use nova_host::Limits;
use nova_link::{Later, Local, Road, Stream};
use nova_model::{plans::*, *};
use std::{
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::sync::watch;

const NONE: Duration = Duration::ZERO;
const ENDED: &str = "It had ended. What runs there now goes on.";

/// The way from a window to its engine. It can be cut, and mended.
struct Wire {
    road: Local,
    up: Arc<AtomicBool>,
    cuts: watch::Receiver<u32>,
}

impl Road for Wire {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            if !self.up.load(SeqCst) {
                return Err(io::ErrorKind::NotConnected.into());
            }
            let mut far = self.road.dial().await?;
            let (near, mut end) = tokio::io::duplex(1 << 16);
            let mut cuts = self.cuts.clone();
            cuts.mark_unchanged();
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut end, &mut far) => {}
                    _ = cuts.changed() => {}
                }
            });
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}

struct Line {
    up: Arc<AtomicBool>,
    cuts: watch::Sender<u32>,
}

impl Line {
    fn open(folder: &Path) -> (Self, Window) {
        let (up, (cuts, heard)) = (Arc::new(AtomicBool::new(true)), watch::channel(0));
        let window = Window::by(Wire { road: Local::of(folder).unwrap(), up: up.clone(), cuts: heard });
        (Self { up, cuts }, window)
    }

    fn cut(&self) {
        self.up.store(false, SeqCst);
        self.cuts.send_modify(|it| *it += 1);
    }

    fn mend(&self) {
        self.up.store(true, SeqCst);
    }
}

fn says(outcome: &Outcome) -> &str {
    if let Outcome::No(no) = outcome { &no.words } else { "yes" }
}

/// Another session of two, whose first turn is at work.
async fn works(w: &mut Window, programs: &mut Programs) -> (ThingId, Program, String) {
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.words("w", "I begin.").await;
    w.until("it is at work", |w| w.busy(thing) && w.words(thing).contains(&"I begin.")).await;
    (thing, p, key)
}

/// Pressed at one device while its line is gone. At another one the work ends, and the person goes on there.
#[tokio::test]
async fn a_stop_that_was_on_its_way_for_long_lets_the_next_turn_go_on() {
    for now in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let (line, mut away) = Line::open(folder.path());
        let mut w = Window::open(folder.path());
        let (thing, mut p, first) = works(&mut w, &mut programs).await;
        away.look_at(thing).await;
        away.until("it sees that too", |w| w.words(thing).contains(&"I begin.") && w.busy(thing)).await;
        line.cut();
        let press = Do { id: ActId::new(), act: away.thing(thing).halt(now) };
        away.send(Up::Do(press.clone()));
        p.end(first, Why::Done).await;
        w.ended(thing, 1).await;
        w.say(thing, "second").await;
        let second = p.begin().await;
        p.words("w2", "Here is").await;
        w.until("the next one is at work", |w| w.words(thing).contains(&"Here is")).await;
        line.mend();
        away.until("the answer to the press", |w| w.done.iter().any(|it| it.0 == press.id)).await;
        p.words("w2", " the second.").await;
        p.end(second, Why::Done).await;
        w.ended(thing, 2).await;
        assert_eq!(w.ends(thing), [Why::Done, Why::Done], "now: {now}");
        assert_eq!(w.words(thing).last(), Some(&"Here is the second."));
        let outcome = &away.done.iter().find(|it| it.0 == press.id).unwrap().1;
        assert_eq!(says(outcome), ENDED);
    }
}

/// The same for one that waited behind it. It begins in the moment in which the other one ends.
#[tokio::test]
async fn a_stop_for_a_turn_that_is_over_leaves_the_message_behind_it() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p, first) = works(&mut w, &mut programs).await;
    let press = w.thing(thing).halt(false);
    let behind = ItemId::new();
    let (text, files, pick) = ("second".into(), vec![], None);
    w.ok(Act::Say { thing, item: behind, text, files, pick, how: How::Next, chosen: vec![], by_hand: vec![] }).await;
    p.end(first, Why::Done).await;
    let second = p.begin().await;
    p.words("w2", "Here").await;
    w.until("the next one is at work", |w| w.words(thing).contains(&"Here")).await;
    assert_eq!(says(&w.act(press).await), ENDED);
    let again = w.thing(thing).halt(false);
    p.end(second, Why::Done).await;
    w.ended(thing, 2).await;
    assert_eq!((w.sent(behind), w.ends(thing)), (Some(Sent::Taken), vec![Why::Done, Why::Done]));
    // Nothing follows, so there is nothing to say of what goes on.
    w.until("it rests", |w| !w.busy(thing)).await;
    assert_eq!(says(&w.act(again).await), "It had already finished.");
}

/// The press takes back what waits and stops the turn. The turn ended in that moment and the message began: it cannot be taken
/// back any more, and the Stop is for it too.
#[tokio::test]
async fn a_stop_is_also_for_the_message_that_the_same_press_takes_back() {
    for now in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let (thing, mut p, first) = works(&mut w, &mut programs).await;
        let task = w.thing(thing).task;
        let behind = ItemId::new();
        let (text, files, pick) = ("second".into(), vec![], None);
        w.ok(Act::Say { thing, item: behind, text, files, pick, how: How::Next, chosen: vec![], by_hand: vec![] })
            .await;
        p.end(first, Why::Done).await;
        let second = p.begin().await;
        p.words("w2", "Here").await;
        w.until("the next one is at work", |w| w.words(thing).contains(&"Here")).await;
        assert_eq!(w.no(Act::TakeBack { item: behind }).await, NoCode::Late);
        // One that was taken back in time says nothing about another one that is at work.
        let other = Act::Halt { thing, task, now, with: vec![ItemId::new()] };
        assert_eq!(says(&w.act(other).await), ENDED);
        w.ok(Act::Halt { thing, task, now, with: vec![behind] }).await;
        if !now {
            assert!(matches!(p.hear().await, Tell::Stop));
            p.end(second, Why::Stopped).await;
        }
        w.ended(thing, 2).await;
        w.until("it rests", |w| !w.busy(thing)).await;
    }
}

/// What the window counts ahead for a message that is on its way is what the engine counts then.
#[tokio::test]
async fn a_stop_right_behind_a_message_ends_the_work_that_it_begins() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p, first) = works(&mut w, &mut programs).await;
    p.end(first, Why::Done).await;
    w.ended(thing, 1).await;
    w.until("it rests", |w| !w.busy(thing)).await;
    let task = w.thing(thing).task + 1;
    let (item, text, files, pick) = (ItemId::new(), "second".into(), vec![], None);
    let say = Act::Say { thing, item, text, files, pick, how: How::Next, chosen: vec![], by_hand: vec![] };
    let halt = Do { id: ActId::new(), act: Act::Halt { thing, task, now: false, with: vec![] } };
    w.send(Up::Do(Do { id: ActId::new(), act: say }));
    w.send(Up::Do(halt.clone()));
    w.until("the answer to the press", |w| w.done.iter().any(|it| it.0 == halt.id)).await;
    assert_eq!(w.done.iter().find(|it| it.0 == halt.id).unwrap().1, Outcome::Ok);
    w.until("it rests again", |w| !w.busy(thing)).await;
}

/// The number is kept over a restart: a press from before it is for what goes on by itself then, and not for what is new.
#[tokio::test]
async fn a_stop_pressed_before_a_restart_is_for_what_goes_on_after_it() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.say(thing, "wait").await;
    w.until("it is at work", |w| w.busy(thing)).await;
    let (before, began) = (w.thing(thing).clone(), w.starts.len());
    host.kill_and_start();
    w.until("the engine again", |w| w.starts.len() > began).await;
    // It goes on by itself, and that is the same work.
    w.until("it goes on", |w| w.busy(thing) && w.thing(thing).task == before.task).await;
    w.ok(before.halt(false)).await;
    w.until("it stopped", |w| !w.busy(thing)).await;
    w.say(thing, "wait").await;
    w.until("something else", |w| w.busy(thing)).await;
    assert_eq!(says(&w.act(before.halt(false)).await), ENDED);
    assert_eq!(w.thing(thing).task, before.task + 1);
    let now = w.thing(thing).halt(false);
    w.ok(now).await;
    w.until("it stopped", |w| !w.busy(thing)).await;
}

/// A window of 0.0.11 names no turn. It stops what runs, as it always did.
#[tokio::test]
async fn a_stop_from_an_older_window_ends_what_runs() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p, first) = works(&mut w, &mut programs).await;
    p.end(first, Why::Done).await;
    w.ended(thing, 1).await;
    w.say(thing, "second").await;
    let second = p.begin().await;
    let old: Act = serde_json::from_value(serde_json::json!({"stop": {"thing": thing}})).unwrap();
    w.ok(old).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    p.end(second, Why::Stopped).await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing), [Why::Done, Why::Stopped]);
}

/// Its program starts only now, and the person has seen enough. That turn is the one that they mean.
#[tokio::test]
async fn a_stop_pressed_before_the_turn_begins_is_for_that_turn() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    w.until("it starts", |w| w.busy(thing)).await;
    let press = w.thing(thing).halt(false);
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.words("w", "I begin.").await;
    w.until("it is at work", |w| w.words(thing).contains(&"I begin.")).await;
    w.ok(press).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    p.end(key, Why::Stopped).await;
    w.ended(thing, 1).await;
    assert_eq!(w.ends(thing), [Why::Stopped]);
}

/// The person chose another agent for the same task. Whoever pressed Stop before meant that task.
#[tokio::test]
async fn a_stop_ends_the_same_task_also_with_another_agent() {
    let folder = tempfile::tempdir().unwrap();
    let ((a, mut of_a), (b, mut of_b)) = (Puppet::new("a", NONE), Puppet::new("b", NONE));
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let (thing, mut p, first) = works(&mut w, &mut of_a).await;
    let press = w.thing(thing).halt(false);
    w.ok(Act::Switch { thing, pick: pick_of("b") }).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    p.end(first, Why::Stopped).await;
    let mut q = of_b.next().await;
    let key = q.begin().await;
    q.words("w2", "I go on.").await;
    w.until("the other one is at work", |w| w.words(thing).contains(&"I go on.")).await;
    w.ok(press).await;
    assert!(matches!(q.hear().await, Tell::Stop));
    q.end(key, Why::Stopped).await;
    w.ended(thing, 2).await;
    assert!(!w.busy(thing));
}

/// The plan of its agent was used up, and the message went once more by itself.
#[tokio::test]
async fn a_stop_ends_the_same_message_also_after_its_plan_opened_again() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], Limits::default());
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    w.until("it is at work", |w| w.busy(thing)).await;
    let press = w.thing(thing).halt(false);
    p.end(key, Why::Limit { until: Some(nova_store::now() + 300) }).await;
    w.until("it waits for its plan", |w| w.thing(thing).waits_for_plan()).await;
    let key = p.begin().await;
    p.words("w", "Now I can.").await;
    w.until("it is at work again", |w| w.words(thing).contains(&"Now I can.")).await;
    w.ok(press).await;
    assert!(matches!(p.hear().await, Tell::Stop));
    p.end(key, Why::Stopped).await;
    w.until("it rests", |w| !w.busy(thing)).await;
}

/// A helper whose program broke goes on once by itself.
#[tokio::test]
async fn a_stop_ends_a_helper_that_was_begun_once_more() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("goes-on"), "say Again at it\nwait").unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let boss = w.thread().await;
    let starts = serde_json::json!({"name": "Counts", "words": "sleep 300\ndie", "wait": false});
    w.say(boss, &format!("tool start {starts}")).await;
    let helper = |w: &Window| w.things.values().find(|it| it.from == Some(boss)).cloned();
    w.until("a helper", |w| helper(w).is_some_and(|it| it.busy())).await;
    let it = helper(&w).unwrap();
    w.look_at(it.id).await;
    let again = "The agent stopped unexpectedly. Nova restarted it.";
    let waits = |w: &Window| w.busy(it.id) && w.words(it.id).contains(&"Again at it");
    w.until("it is at it again", waits).await;
    assert_eq!(w.notes(it.id), [again]);
    assert!(it.task > 0 && w.thing(it.id).task == it.task, "it is the same work");
    w.ok(it.halt(false)).await;
    w.ended(it.id, 2).await;
    assert_eq!(w.ends(it.id).last(), Some(&Why::Stopped));
}

/// It rests and waits for a command of its own. What it does with that is still the same.
#[tokio::test]
async fn a_stop_ends_a_session_that_its_own_command_woke() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("left"), "say It is there ;; wait\n").unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.look_at(thing).await;
    let command = if cfg!(windows) { "$ ping -n 3 127.0.0.1 >nul" } else { "$ sleep 2" };
    w.say(thing, &format!("tool open {}", serde_json::json!({"what": command, "wake": true}))).await;
    w.ended(thing, 1).await;
    w.until("it waits for the command", |w| !w.busy(thing) && !w.thing(thing).commands.is_empty()).await;
    let row = w.thing(thing).clone();
    let before = row.task;
    w.until("it woke", |w| w.busy(thing) && w.words(thing).contains(&"It is there")).await;
    assert!(before > 0 && w.thing(thing).task == before, "it is the same work");
    w.ok(row.halt(false)).await;
    w.ended(thing, 2).await;
    assert_eq!(w.ends(thing).last(), Some(&Why::Stopped));
    w.until("it rests", |w| !w.busy(thing)).await;
    w.say(thing, "say Something else").await;
    w.ended(thing, 3).await;
    assert_eq!(w.thing(thing).task, before + 1, "and what the person says next is new");
}

/// A step that was begun again is another one, and so is a plan that was started again.
#[tokio::test]
async fn a_stop_for_a_step_names_the_try_that_one_saw() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, step) = (w.thread_with(pick_of("a")).await, StepId::new());
    let does = |act| Act::Plan(act);
    let set = |set| Act::Plan(DoPlan::Step { thing, step, set });
    w.ok(set(Set::New { words: "Four".into(), after: None })).await;
    w.ok(set(Set::By(By::Helper(None)))).await;
    let id = PlanId::of(thing);
    w.until("the plan", |w| w.plans.get(&id).is_some_and(|it| it.steps.len() == 1)).await;
    let start = w.plans[&id].start();
    w.ok(does(start)).await;
    w.until("the step works", |w| w.plans[&id].steps[0].state == State::Works).await;
    let press = |w: &Window, only: Option<StepId>| {
        Act::Plan(DoPlan::Stop { thing, step: only, seen: Some(w.plans[&id].run(only)) })
    };
    let (one, all) = (press(&w, Some(step)), press(&w, None));
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.words("w", "I cannot.").await;
    p.end(key, Why::Failed("No".into())).await;
    w.until("the step ended", |w| matches!(w.plans[&id].steps[0].state, State::Stopped(_))).await;
    w.ok(does(DoPlan::Again { thing, step, times: 0 })).await;
    w.until("it works again", |w| w.plans[&id].steps[0].state == State::Works).await;
    let again = "This has restarted since then, so it keeps running.";
    assert_eq!(says(&w.act(one).await), again);
    assert!(w.plans[&id].steps[0].then.is_none(), "the new try goes on");
    let now = press(&w, Some(step));
    w.ok(now).await;
    w.until("the step stopped", |w| matches!(w.plans[&id].steps[0].state, State::Stopped(_))).await;
    // All of it, started once more for one step that is new.
    let five = StepId::new();
    let new = Set::New { words: "Five".into(), after: Some(step) };
    w.ok(does(DoPlan::Step { thing, step: five, set: new })).await;
    w.ok(does(DoPlan::Step { thing, step: five, set: Set::Needs(Some(vec![])) })).await;
    w.until("it can be started", |w| w.plans[&id].can_start()).await;
    let start = w.plans[&id].start();
    w.ok(does(start)).await;
    w.until("it was started twice", |w| w.plans[&id].starts == 2).await;
    assert_eq!(says(&w.act(all).await), again);
    let now = press(&w, None);
    w.ok(now).await;
}

/// What an older version sends is read, and what this one sends an older one reads.
#[test]
fn an_older_version_reads_these_presses_and_sends_its_own() {
    let thing = ThingId::new();
    let mut it = Thing::new(thing, WorkspaceId::new(), Kind::Thread { pick: None }, "a".into(), 1);
    // An engine that counts nothing gets the press that it knows.
    assert_eq!((it.halt(false), it.halt(true)), (Act::Stop { thing }, Act::End { thing }));
    assert!(serde_json::to_value(&it).unwrap().get("task").is_none());
    it.task = 3;
    assert_eq!(it.halt(false), Act::Halt { thing, task: 3, now: false, with: vec![] });
    let old = serde_json::json!({"stop": {"thing": thing, "step": null}});
    let stop: DoPlan = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(stop, DoPlan::Stop { thing, step: None, seen: None });
    assert_eq!(serde_json::to_value(&stop).unwrap(), old);
    let old = serde_json::json!({"job": {"thing": thing, "job": thing.0, "on": false}});
    let stop: Act = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(stop, Act::Job { thing, job: JobId(thing.0), on: false, since: None });
    assert_eq!(serde_json::to_value(&stop).unwrap(), old);
}
