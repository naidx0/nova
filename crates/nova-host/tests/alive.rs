//! How many programs of agents live while nothing happens, for how long after their last use, and when one goes.
#![allow(clippy::unwrap_used)]

use crate::{desk, leave::Asks, thrift::Tools};

use desk::{puppet::*, *};
use nova_agents::{Agent, Event, Later, Session, Start, Tell};
use nova_host::Limits;
use nova_model::{tools::short, *};
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::{sync::mpsc, time::timeout};

/// One program: whose it is, when its last turn ended and when it went.
struct Life {
    agent: String,
    /// The session that it is for.
    of: Option<String>,
    rests: Instant,
    gone: Option<Instant>,
    resumed: bool,
}

type Lives = Arc<Mutex<Vec<Life>>>;

/// An agent whose program lives as the real one does and whose turns are short. It says what it left running where the real
/// one says it.
struct Counted {
    name: String,
    says_left: bool,
    hears_anew: bool,
    waits_unseen: bool,
    lives: Lives,
}

impl Agent for Counted {
    fn name(&self) -> &str {
        &self.name
    }

    fn says_what_it_left(&self) -> bool {
        self.says_left
    }

    fn hears_anew(&self) -> bool {
        self.hears_anew
    }

    fn waits_unseen(&self) -> bool {
        self.waits_unseen
    }

    fn holds(&self, _: Rights) -> bool {
        true
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        let can = Can { resume: true, ..Can::default() };
        let (name, label) = (self.name.clone(), self.name.clone());
        Box::pin(async move { AgentInfo { name, label, signed_in: Some(true), can, ..AgentInfo::default() } })
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        Box::pin(async move {
            let ((tell, mut told), (events, heard)) = (mpsc::channel(8), mpsc::channel(64));
            let (now, lives, says_left) = (Instant::now(), self.lives.clone(), self.says_left);
            let at = {
                let mut all = lives.lock().unwrap();
                let agent = self.name.clone();
                let env = start.tools.iter().flat_map(|it| &it.env);
                let of = env.clone().find(|it| it.0 == nova_agents::runs::SESSION).map(|it| it.1.clone());
                all.push(Life { agent, of, rests: now, gone: None, resumed: start.resume.is_some() });
                all.len() - 1
            };
            let _ = events.send(Event::Ready { resume: Some("a-talk".into()), model: None }).await;
            tokio::spawn(async move {
                while let Some(told) = told.recv().await {
                    let Tell::Say { key, text, .. } = told else { continue };
                    let _ = events.send(Event::Began(Some(key.clone()))).await;
                    if text.contains("test it") {
                        let call = Call { tool: Tool::Run, target: "cargo test".into(), ..Call::default() };
                        for state in [CallState::Running, CallState::Done] {
                            let call = Call { state, ..call.clone() };
                            let _ = events.send(Event::Call { part: "c".into(), call }).await;
                        }
                    }
                    if text.contains("serve it") && says_left {
                        let _ = events.send(Event::Left(1, vec!["npm run dev".into()])).await;
                    }
                    let _ = events.send(Event::Words { part: key.clone(), more: "Done.".into() }).await;
                    let _ = events.send(Event::Ended(Some(key), Why::Done)).await;
                    lives.lock().unwrap()[at].rests = Instant::now();
                }
                lives.lock().unwrap()[at].gone = Some(Instant::now());
            });
            Session { tell, events: heard, straight: Default::default() }
        })
    }
}

/// The seven that Nova knows, as their drivers are.
fn seven(lives: &Lives) -> Vec<Arc<dyn Agent>> {
    let all = nova_agents::agents(vec![]).into_iter().filter(|it| it.name() != "copilot");
    let one = |it: Arc<dyn Agent>| {
        let (name, says_left) = (it.name().to_owned(), it.says_what_it_left());
        let (hears_anew, waits_unseen) = (it.hears_anew(), it.waits_unseen());
        Arc::new(Counted { name, says_left, hears_anew, waits_unseen, lives: lives.clone() }) as Arc<dyn Agent>
    };
    all.map(one).collect()
}

fn here(folder: &Path, agents: Vec<Arc<dyn Agent>>, limits: Limits) -> nova_host::Within {
    let options = nova_host::Options {
        folder: folder.into(),
        name: "Here".into(),
        agents,
        limits,
        tools: Some(("nova".into(), vec!["mcp".into()])),
        outside: vec![],
        keys: None,
    };
    nova_host::Within::new(options, None)
}

/// A session in which its agent ran a command that is over, and its program.
async fn worked(w: &mut Window, programs: &mut Programs) -> (ThingId, Program) {
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "run the tests").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let call = Call { tool: Tool::Run, target: "cargo test".into(), state: CallState::Done, ..Call::default() };
    p.tell(Event::Call { part: "c".into(), call }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    // Nobody looks at it any more.
    w.send(Up::Close { thing });
    (thing, p)
}

/// Something that runs for this session until this is dropped. The system knows it by its mark.
pub struct Runs(PathBuf, #[allow(dead_code, reason = "on Windows it ends with this")] nova_agents::runs::Started);

impl Drop for Runs {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn runs_for(thing: ThingId, folder: &Path) -> Runs {
    let on = folder.join("goes-on");
    std::fs::write(&on, "").unwrap();
    let command = if cfg!(windows) { "ping -n 90 127.0.0.1 >nul" } else { "while [ -e goes-on ]; do sleep 0.1; done" };
    let env = [(nova_agents::runs::SESSION.to_owned(), thing.to_string())];
    Runs(on, nova_agents::runs::pretends(command, folder, &env).unwrap())
}

/// Codex, Antigravity, Grok Build, Devin and OpenCode do not say what they left running. After their first command each of them
/// stayed for ten minutes, however many there were, and held its folder on Windows for as long.
#[tokio::test]
async fn five_stay_ready_also_of_agents_that_do_not_say_what_they_left() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    // What ended it may still tell of for so long.
    let wakes = Duration::from_millis(300);
    let _host = Here::with(folder.path(), &[&a], Limits { ready: 5, wakes, again: wakes, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let mut all = vec![worked(&mut w, &mut programs).await];
    // What the first one started still runs, and somebody looks at the second.
    let runs = runs_for(all[0].0, folder.path());
    all.push(worked(&mut w, &mut programs).await);
    let mut other = Window::open(folder.path());
    other.look_at(all[1].0).await;
    for _ in 0..6 {
        all.push(worked(&mut w, &mut programs).await);
    }
    timeout(LONG_ENOUGH, all[2].1.events.closed()).await.expect("all eight stay");
    w.wait(500).await;
    let there = |all: &[(ThingId, Program)]| all.iter().map(|(_, p)| !p.events.is_closed()).collect::<Vec<_>>();
    assert_eq!(there(&all), [true, true, false, true, true, true, true, true]);
    // It goes on where it was.
    w.look_at(all[2].0).await;
    w.say(all[2].0, "and now?").await;
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"));
    p.answer("Here.").await;
    w.ended(all[2].0, 2).await;
    w.send(Up::Close { thing: all[2].0 });
    all[2].1 = p;
    timeout(LONG_ENOUGH, all[3].1.events.closed()).await.expect("six stay");
    drop(runs);
    timeout(LONG_ENOUGH, all[0].1.events.closed()).await.expect("nobody looks again whether that has ended");
    w.wait(200).await;
    assert_eq!(there(&all), [false, true, true, false, true, true, true, true]);
    assert!(all.iter().all(|(thing, _)| w.notes(*thing).is_empty()), "nothing ended with them");
}

/// A program of an engine that was killed takes a moment to end. A talk has to wait for that, else two are at work in it. But
/// the person waited, too, with an empty list, and at each other start until all programs of the computer were looked at.
#[cfg(unix)]
#[tokio::test]
async fn the_list_does_not_wait_for_what_an_engine_before_left_and_each_talk_does() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let limits = || Limits { before: LONG_ENOUGH * 10, ..Limits::default() };
    let host = Here::with(folder.path(), &[&a], limits());
    let mut w = Window::open(folder.path());
    let (thing, _) = worked(&mut w, &mut programs).await;
    w.close().await;
    drop(host);
    // It ends when the other end of its line does.
    let mut left = std::process::Command::new("/bin/sh")
        .args(["-c", "read -r _; true", "nova-watch", "1", &thing.to_string()])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();

    let _host = Here::with(folder.path(), &[&a], limits());
    let mut w = Window::open(folder.path());
    w.until("the list", |w| w.things.contains_key(&thing)).await;
    w.look_at(thing).await;
    w.say(thing, "and now?").await;
    w.wait(300).await;
    assert!(programs.none(), "two at once");
    drop(left.stdin.take());
    left.wait().unwrap();
    let mut p = programs.next().await;
    assert_eq!(p.resume.as_deref(), Some("a-talk"));
    p.answer("Here.").await;
    w.ended(thing, 2).await;
}

/// The same for the one that nobody looks at.
#[tokio::test]
async fn an_agent_that_does_not_say_what_it_left_leaves_its_folder_as_soon_as_the_others() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let long = Duration::from_secs(60);
    let ms = Duration::from_millis;
    let limits = Limits { unseen: ms(300), wakes: ms(300), again: ms(300), idle: long, ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let (runs, p) = worked(&mut w, &mut programs).await;
    let still = runs_for(runs, folder.path());
    let (_, over) = worked(&mut w, &mut programs).await;
    timeout(LONG_ENOUGH, over.events.closed()).await.expect("it holds its folder for ten minutes");
    w.wait(1_000).await;
    assert!(!p.events.is_closed(), "what it left running still runs");
    drop(still);
    timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays though that has ended");
    assert!(w.notes(runs).is_empty(), "{:?}", w.notes(runs));
}

/// What ran behind the turn has ended, and the agent is about to say what came of it when Nova wants room for its update.
#[tokio::test]
async fn an_agent_that_is_about_to_wake_is_not_let_go() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let wakes = Duration::from_secs(2);
    let _host = Here::with(folder.path(), &[&a], Limits { wakes, again: wakes, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "run the tests").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let runs = runs_for(thing, folder.path());
    let call = Call { tool: Tool::Run, target: "cargo test".into(), state: CallState::Done, ..Call::default() };
    p.tell(Event::Call { part: "c".into(), call }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    drop(runs);
    w.wait(300).await;
    let newer = folder.path().join("newer");
    std::fs::write(&newer, "another program").unwrap();
    let mut asks = Asks::of(folder.path(), &newer).await;
    w.wait(100).await;
    p.tell(Event::Began(None)).await;
    p.tell(Event::Words { part: "w".into(), more: "All tests are green.".into() }).await;
    p.tell(Event::Ended(None, Why::Done)).await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["All tests are green."]);
    asks.until(Stays::Leaves).await;
}

/// It rested long enough and is about to go when somebody writes to it. That is for the program that is there: it does not end
/// under the message, and nobody waits for a new one. Both ways out: as nobody looks at it, and after its whole rest.
#[tokio::test]
async fn an_agent_that_is_written_to_as_it_is_about_to_go_stays() {
    let ms = Duration::from_millis;
    let long = Duration::from_secs(60);
    for (unseen, idle) in [(ms(600), long), (long, ms(600))] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
        let limits = Limits { unseen, idle, wakes: ms(100), again: ms(100), ..Limits::default() };
        let _host = Here::with(folder.path(), &[&a], limits);
        let mut w = Window::open(folder.path());
        let (thing, mut p) = worked(&mut w, &mut programs).await;
        std::fs::write(folder.path().join("holds-rests"), thing.to_string()).unwrap();
        while !folder.path().join("held-rests").exists() {
            w.wait(5).await;
        }
        w.look_at(thing).await;
        w.say(thing, "and now?").await;
        w.wait(100).await;
        std::fs::remove_file(folder.path().join("holds-rests")).unwrap();
        p.answer("Here.").await;
        w.ended(thing, 2).await;
        assert!(programs.none(), "nobody had to begin anew");
        assert_eq!(w.notes(thing), [""; 0]);
    }
}

/// Where memory is short only the two that were used last stay ready, and for a minute. Not the one that somebody looks at,
/// and none that left something running. With room again there are five, and for as long as ever.
#[tokio::test]
async fn where_memory_runs_short_two_rest_and_not_for_long() {
    static SHORT: AtomicBool = AtomicBool::new(false);
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let (tight, wakes) = (Duration::from_secs(4), Duration::from_millis(300));
    let short = |_| SHORT.load(SeqCst);
    let _host = Here::with(folder.path(), &[&a], Limits { ready: 5, short, tight, wakes, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let mut other = Window::open(folder.path());
    let mut all = vec![worked(&mut w, &mut programs).await];
    let _runs = runs_for(all[0].0, folder.path());
    all.push(worked(&mut w, &mut programs).await);
    other.look_at(all[1].0).await;
    for _ in 0..2 {
        all.push(worked(&mut w, &mut programs).await);
    }
    let there = |all: &[(ThingId, Program)]| all.iter().map(|(_, p)| !p.events.is_closed()).collect::<Vec<_>>();
    w.wait(500).await;
    assert_eq!(there(&all), [true; 4], "there is room");
    SHORT.store(true, SeqCst);
    // It hears of that when the next one comes to rest.
    all.push(worked(&mut w, &mut programs).await);
    timeout(LONG_ENOUGH, all[2].1.events.closed()).await.expect("three stay");
    assert_eq!(there(&all), [true, true, false, true, true]);
    for n in [3, 4] {
        timeout(LONG_ENOUGH, all[n].1.events.closed()).await.expect("it rests for ten minutes");
    }
    w.wait(500).await;
    assert_eq!(there(&all), [true, true, false, false, false], "one is looked at, and one left something running");
    other.send(Up::Close { thing: all[1].0 });
    timeout(LONG_ENOUGH, all[1].1.events.closed()).await.expect("it stays though nobody looks any more");
    SHORT.store(false, SeqCst);
    for _ in 0..3 {
        all.push(worked(&mut w, &mut programs).await);
    }
    w.wait(tight.as_millis() as u64 + 1_000).await;
    assert_eq!(there(&all), [true, false, false, false, false, true, true, true]);
    // Whoever comes back finds the same talk.
    w.look_at(all[2].0).await;
    w.say(all[2].0, "and now?").await;
    assert_eq!(programs.next().await.resume.as_deref(), Some("a-talk"));
}

/// A timer that Antigravity set for itself, a helper within its program, a browser that it holds open: the system sees none
/// of them, so with these it stays as long as ever. Most calls are no such thing.
#[tokio::test]
async fn what_the_system_cannot_see_keeps_an_agent_as_before() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let ms = Duration::from_millis;
    let limits = Limits { unseen: ms(300), wakes: ms(300), idle: Duration::from_secs(60), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let other = |name: &str| Tool::Other(name.into());
    let (running, done) = (CallState::Running, CallState::Done);
    let hidden = [
        vec![(other("schedule"), done)],
        vec![(other("Set a timer"), running)],
        vec![(other(""), done)],
        vec![(other("Chrome"), done)],
        vec![(Tool::Agent, done)],
        // A command of which it says only what it is for: see `Call::titled`.
        vec![(Tool::Run, running)],
        vec![(other("schedule"), done), (Tool::Run, done)],
    ];
    // Many say first only that there is a call, and then what it is.
    let seen = [
        vec![(other("read_file"), running), (Tool::Read, done)],
        vec![(other("run_terminal_command"), running), (Tool::Run, done)],
        vec![(other("nova find"), done)],
        vec![(other("mcp_nova_find"), done)],
        vec![(other("Listed MCP tools for nova"), done)],
        vec![(other("3 todos"), done)],
    ];
    let (stays, count) = (hidden.len(), hidden.len() + seen.len());
    let mut all = vec![];
    for (n, calls) in hidden.into_iter().chain(seen).enumerate() {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        for (at, (tool, state)) in calls.into_iter().enumerate() {
            // Only in the last of those that stay these are two calls.
            let part = if n == stays - 1 { at.to_string() } else { "c".into() };
            let titled = tool == Tool::Run && state == running;
            p.tell(Event::Call { part, call: Call { tool, state, titled, ..Call::default() } }).await;
        }
        p.end(key, Why::Done).await;
        w.ended(thing, 1).await;
        w.send(Up::Close { thing });
        all.push(p);
    }
    for (n, p) in all.iter().enumerate().skip(stays) {
        timeout(LONG_ENOUGH, p.events.closed()).await.unwrap_or_else(|_| panic!("{n} of {count} stays"));
    }
    w.wait(1_000).await;
    let there: Vec<_> = all.iter().take(stays).map(|p| !p.events.is_closed()).collect();
    assert_eq!(there, vec![true; stays]);
}

/// What an agent says still goes on in it, a timer that it set, a browser that it holds open: that ended after ten minutes,
/// because the system knows none of them. What is over, or was stopped, keeps nobody longer than before.
#[tokio::test]
async fn a_timer_a_helper_and_a_browser_keep_their_agent_also_through_a_long_rest() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let ms = Duration::from_millis;
    let limits = Limits { unseen: ms(200), wakes: ms(200), again: ms(200), idle: ms(600), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let other = |name: &str| Tool::Other(name.into());
    let (running, done) = (CallState::Running, CallState::Done);
    let all = [
        (other("schedule"), done, Why::Done, true),
        (other("Set a timer"), done, Why::Done, true),
        (other("Chrome"), done, Why::Done, true),
        (Tool::Agent, running, Why::Done, true),
        (other("watch"), running, Why::Done, true),
        (Tool::Agent, done, Why::Done, false),
        (other("weather"), done, Why::Done, false),
        (other("watch"), running, Why::Stopped, false),
    ];
    let mut there = vec![];
    for (tool, state, why, stays) in all {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        let is = format!("{tool:?} {state:?} {why:?}");
        p.tell(Event::Call { part: "c".into(), call: Call { tool, state, ..Call::default() } }).await;
        p.end(key, why).await;
        w.ended(thing, 1).await;
        w.send(Up::Close { thing });
        there.push((is, p, stays));
    }
    w.wait(2_500).await;
    let is: Vec<_> = there.iter().map(|(is, p, _)| (&**is, !p.events.is_closed())).collect();
    assert_eq!(is, there.iter().map(|(is, _, stays)| (&**is, *stays)).collect::<Vec<_>>());
}

/// "Look again in an hour", and nobody looks: whatever ends such an agent, its talk says what ended with it.
#[tokio::test]
async fn what_ends_with_an_agent_after_four_hours_is_said_in_its_talk() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let ms = Duration::from_millis;
    let limits =
        Limits { unseen: ms(100), wakes: ms(100), again: ms(100), idle: ms(300), inside: ms(900), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let other = |name: &str| Tool::Other(name.into());
    let (running, done) = (CallState::Running, CallState::Done);
    let ended = |what: &str| vec![format!("{LONG_REST} {what}. Send a message to continue.")];
    let all = [
        (vec![(other("ScheduleWakeup"), done)], ended("a timer")),
        (
            vec![(other("schedule"), done), (other("Set a timer"), done), (other("Chrome"), done)],
            ended("a browser and 2 timers"),
        ),
        (vec![(Tool::Agent, running)], ended("a helper")),
        (vec![(other("watch"), running)], ended("something that was still running")),
        (vec![(other("weather"), done)], vec![]),
        // However often it was used it is one, and that alone is nothing that one waits for.
        (vec![(other("Chrome"), done); 3], ended("a browser")),
        (vec![(other("Chrome"), done), (other("schedule"), done)], ended("a browser and a timer")),
    ];
    for (calls, says) in all {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        for (n, (tool, state)) in calls.into_iter().enumerate() {
            p.tell(Event::Call { part: n.to_string(), call: Call { tool, state, ..Call::default() } }).await;
        }
        p.end(key, Why::Done).await;
        w.ended(thing, 1).await;
        timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays for ever");
        w.wait(300).await;
        assert_eq!(w.notes(thing), says);
        let stands = !says.is_empty() && says != ended("a browser");
        assert_eq!(w.things[&thing].mark == Mark::Stopped, stands, "{:?}", w.things[&thing]);
        // It goes on where it was.
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        assert_eq!(p.resume.as_deref(), Some("a-talk"));
        p.answer("yes").await;
        w.ended(thing, 2).await;
        w.send(Up::Close { thing });
    }
}

/// A session in which these calls were made, one after the other, and what its agent says it left: nothing.
async fn called(w: &mut Window, programs: &mut Programs, calls: &[Call], says_left: bool) -> (ThingId, Program) {
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "go on").await;
    let mut p = programs.next().await;
    calls_in_a_turn(&mut p, calls, says_left, Why::Done).await;
    w.ended(thing, 1).await;
    (thing, p)
}

async fn calls_in_a_turn(p: &mut Program, calls: &[Call], says_left: bool, why: Why) {
    let key = p.begin().await;
    for (n, call) in calls.iter().enumerate() {
        p.tell(Event::Call { part: format!("{key} {n}"), call: call.clone() }).await;
    }
    if says_left {
        p.tell(Event::Left(0, vec![])).await;
    }
    p.end(key, why).await;
}

fn used(name: &str) -> Call {
    Call { tool: Tool::Other(name.into()), state: CallState::Done, ..Call::default() }
}

const LONG_REST: &str = "The agent closed after 4 hours without activity. This stopped with it";
const ENDED: &str = "The agent closed, and everything it had left running stopped";

/// Claude Code and OMP say that nothing runs on, and mean commands and helpers. A timer and a browser they do not count, so
/// "look again in 5 minutes" was lost when one looked at another session for two.
#[tokio::test]
async fn a_timer_and_a_browser_keep_also_an_agent_that_says_what_it_left() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let ms = Duration::from_millis;
    let limits = Limits { unseen: ms(200), wakes: ms(200), again: ms(200), idle: ms(600), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let browser = |holds| Call { tool: Tool::Web, state: CallState::Done, holds: Some(holds), ..Call::default() };
    let to = |target: &str| Call { target: target.into(), ..used("Playwright's browser") };
    let all = [
        ("a wakeup", vec![used("ScheduleWakeup")], true),
        ("a routine of its own", vec![used("CronCreate")], true),
        ("a browser of a server", vec![to("https://example.com")], true),
        ("Edge", vec![used("Edge")], true),
        ("its own browser", vec![browser(true)], true),
        ("its own browser, closed", vec![browser(true), browser(false)], false),
        ("a browser of a server, closed", vec![to("https://example.com"), to("close")], false),
        ("one that was refused", vec![Call { state: CallState::Failed, ..used("ScheduleWakeup") }], false),
        ("a look at them", vec![used("CronList")], false),
        ("one less", vec![used("CronDelete")], false),
        ("a calendar", vec![used("calendar schedule meeting")], false),
        ("a tool of a server", vec![used("shop find")], false),
    ];
    let mut there = vec![];
    for (is, calls, stays) in all {
        let (thing, p) = called(&mut w, &mut programs, &calls, true).await;
        w.send(Up::Close { thing });
        there.push((is, p, stays));
    }
    w.wait(2_500).await;
    let is: Vec<_> = there.iter().map(|(is, p, _)| (*is, !p.events.is_closed())).collect();
    assert_eq!(is, there.iter().map(|(is, _, stays)| (*is, *stays)).collect::<Vec<_>>());
}

/// It rang, the agent looked again, and there is none any more. One that rings again and again goes on.
#[tokio::test]
async fn a_timer_that_has_rung_keeps_nobody() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let ms = Duration::from_millis;
    let limits = Limits { unseen: ms(200), wakes: ms(200), again: ms(200), idle: ms(600), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let mut there = vec![];
    for (name, stays) in [("ScheduleWakeup", false), ("CronCreate", true)] {
        let (thing, p) = called(&mut w, &mut programs, &[used(name)], true).await;
        w.wait(300).await;
        p.tell(Event::Began(None)).await;
        p.words("w", "The build is green.").await;
        p.tell(Event::Ended(None, Why::Done)).await;
        w.ended(thing, 2).await;
        w.send(Up::Close { thing });
        there.push((thing, p, stays));
    }
    w.wait(2_000).await;
    for (thing, p, stays) in there {
        assert_eq!((!p.events.is_closed(), w.notes(thing)), (stays, vec![]));
    }
}

/// Whatever ends it: another right, a program that dies, a computer that slept through all of its hours.
#[tokio::test]
async fn what_ends_a_timer_before_its_time_says_so_in_the_talk() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let _host = Here::with(folder.path(), &[&a], Limits::default());
    let mut w = Window::open(folder.path());
    let ended = format!("{ENDED} a timer. Send a message to continue.");
    let says = vec![&*ended];
    let timer = [used("ScheduleWakeup")];

    let (thing, p) = called(&mut w, &mut programs, &timer, true).await;
    p.leaves().await;
    w.until("a program that died", |w| w.things[&thing].mark == Mark::Stopped && !w.notes(thing).is_empty()).await;
    assert_eq!(w.notes(thing), says);

    // It slept for an hour, and the timer goes on where it was.
    let (thing, mut p) = called(&mut w, &mut programs, &timer, true).await;
    nova_store::AHEAD.fetch_add(3_600_000, std::sync::atomic::Ordering::Relaxed);
    w.say(thing, "and now?").await;
    p.answer("I still wait.").await;
    w.ended(thing, 2).await;
    assert!(programs.none() && w.notes(thing).is_empty());
    nova_store::AHEAD.fetch_add(5 * 3_600_000, std::sync::atomic::Ordering::Relaxed);
    w.say(thing, "and now?").await;
    programs.next().await.answer("Here.").await;
    w.ended(thing, 3).await;
    assert_eq!(w.notes(thing), says, "it slept for longer than any stays");

    let (thing, _p) = called(&mut w, &mut programs, &timer, true).await;
    w.ok(Act::RightsHere { thing, rights: Some(Rights::Reads) }).await;
    w.say(thing, "and now?").await;
    programs.next().await.answer("Here.").await;
    w.ended(thing, 2).await;
    assert_eq!(w.notes(thing), says, "it may less now");
}

/// Nova ended, and with it all of its agents. "Look again in an hour" is in the program alone: whoever waited for that hears
/// it once and goes on. One that nobody looked at had left by itself, one had rung, and nobody waits for a browser.
#[tokio::test]
async fn a_timer_that_ended_with_the_engine_is_told_once_and_one_that_had_left_is_nothing_new() {
    let folder = tempfile::tempdir().unwrap();
    let ms = Duration::from_millis;
    let limits = Limits { unseen: ms(200), wakes: ms(200), again: ms(200), idle: ms(600), ..Limits::default() };
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let mut host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let (timed, p) = called(&mut w, &mut programs, &[used("CronCreate"), used("ScheduleWakeup")], true).await;
    let (left, q) = called(&mut w, &mut programs, &[], true).await;
    let (looks, r) = called(&mut w, &mut programs, &[used("Chrome")], true).await;
    let (rang, s) = called(&mut w, &mut programs, &[used("ScheduleWakeup")], true).await;
    s.tell(Event::Began(None)).await;
    s.words("w", "The build is green.").await;
    s.tell(Event::Ended(None, Why::Done)).await;
    w.ended(rang, 2).await;
    [timed, left, looks, rang].into_iter().for_each(|thing| w.send(Up::Close { thing }));
    timeout(LONG_ENOUGH, q.events.closed()).await.unwrap();
    assert!(!p.events.is_closed(), "its timer keeps it");
    for again in [false, true] {
        drop(host);
        host = Here::with(folder.path(), &[&a], limits);
        w = Window::open(folder.path());
        w.look_at(timed).await;
        if !again {
            let mut p = programs.next().await;
            let Tell::Say { key, text, .. } = p.hear().await else { panic!("not a message") };
            let said = format!("{text:?}");
            p.tell(Event::Began(Some(key.clone()))).await;
            p.words(&key, "I set it again.").await;
            p.end(key, Why::Done).await;
            assert!(said.contains("what you waited for ended with it") && said.contains("2 timers"), "{said}");
            w.ended(timed, 2).await;
        }
        w.wait(600).await;
        assert!(programs.none(), "again: {again}");
        for thing in [left, looks, rang] {
            w.look_at(thing).await;
            assert_eq!((w.notes(thing), w.ends(thing).last()), (vec![], Some(&Why::Done)));
        }
    }
    drop((host, r, s));
}

/// The hour within which it goes on begins with the end of the engine, not with the last time that somebody worked.
#[tokio::test]
async fn as_long_as_somebody_waits_for_something_the_engine_says_that_it_is_there() {
    let folder = tempfile::tempdir().unwrap();
    let limits = Limits { tick: Duration::from_millis(100), ..Limits::default() };
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(2 * 3600);
    let file = || std::fs::File::options().write(true).open(folder.path().join("alive")).unwrap();
    let (_quiet, _p) = called(&mut w, &mut programs, &[used("Chrome")], true).await;
    w.wait(600).await;
    file().set_modified(long_ago).unwrap();
    w.wait(600).await;
    assert_eq!(file().metadata().unwrap().modified().unwrap(), long_ago, "nobody waits, so nothing is written");
    let (timed, _q) = called(&mut w, &mut programs, &[used("CronCreate")], true).await;
    w.wait(600).await;
    file().set_modified(long_ago).unwrap();
    w.wait(600).await;
    drop(host);
    let _host = Here::with(folder.path(), &[&a], limits);
    w = Window::open(folder.path());
    w.look_at(timed).await;
    programs.next().await.answer("I set it again.").await;
    w.ended(timed, 2).await;
}

/// Stop is for what goes on now. "Look again in an hour" from the turn before is none of that.
#[tokio::test]
async fn a_stop_leaves_the_timer_of_an_earlier_turn() {
    let folder = tempfile::tempdir().unwrap();
    let ms = Duration::from_millis;
    for says_left in [true, false] {
        let (a, mut programs) = Puppet::with("a", Duration::ZERO, says_left);
        let limits = Limits { unseen: ms(200), wakes: ms(200), again: ms(200), idle: ms(600), ..Limits::default() };
        let at = folder.path().join(says_left.to_string());
        let _host = Here::with(&at, &[&a], limits);
        let mut w = Window::open(&at);
        let timer = [used("schedule")];
        let (kept, mut p) = called(&mut w, &mut programs, &timer, says_left).await;
        w.say(kept, "and this").await;
        calls_in_a_turn(&mut p, &[used("weather")], says_left, Why::Stopped).await;
        w.ended(kept, 2).await;
        let (over, mut q) = called(&mut w, &mut programs, &[], says_left).await;
        w.say(over, "and this").await;
        calls_in_a_turn(&mut q, &timer, says_left, Why::Stopped).await;
        w.ended(over, 2).await;
        [kept, over].into_iter().for_each(|thing| w.send(Up::Close { thing }));
        w.wait(2_000).await;
        assert_eq!([&p, &q].map(|p| !p.events.is_closed()), [true, false], "says what it left: {says_left}");
    }
}

/// Codex, Grok Build and Devin: their helper works on behind the turn and is done. It counted as running for four hours, and
/// then a session that was done long ago said "Stopped".
#[tokio::test]
async fn a_helper_that_is_done_behind_its_turn_is_over() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let ms = Duration::from_millis;
    let limits = Limits { unseen: ms(100), wakes: ms(100), again: ms(100), idle: ms(500), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let helper = Call { tool: Tool::Agent, behind: true, state: CallState::Running, ..Call::default() };
    let watch = Call { state: CallState::Running, ..used("watch") };
    for call in [helper, watch] {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        p.tell(Event::Call { part: "h".into(), call: call.clone() }).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 1).await;
        w.send(Up::Close { thing });
        w.wait(1_200).await;
        assert!(!p.is_gone(), "{:?} still runs", call.tool);
        p.tell(Event::Call { part: "h".into(), call: Call { state: CallState::Done, ..call.clone() } }).await;
        timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays for one that is done");
        w.wait(200).await;
        assert_eq!((w.notes(thing), w.things[&thing].mark == Mark::Stopped), (vec![], false), "{:?}", call.tool);
    }
}

/// To and fro between four sessions: after two minutes out of sight each of them would begin anew at every round. Whoever
/// comes back to one within ten minutes finds it there from then on.
#[tokio::test]
async fn to_and_fro_between_four_sessions_starts_none_anew_each_time() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let ms = Duration::from_millis;
    // Each is out of sight for longer than the one, and a round is far shorter than the other, also on a slow machine.
    let limits = Limits { unseen: ms(400), idle: ms(3_000), ..Limits::default() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let mut all = vec![];
    for _ in 0..4 {
        all.push(w.thread_with(pick_of("a")).await);
        w.send(Up::Close { thing: *all.last().unwrap() });
    }
    let mut there: Vec<Option<Program>> = all.iter().map(|_| None).collect();
    let mut begun = vec![];
    for round in 0..6 {
        for (n, thing) in all.iter().enumerate() {
            w.look_at(*thing).await;
            w.say(*thing, "go on").await;
            if there[n].as_ref().is_none_or(|p| p.events.is_closed()) {
                there[n] = Some(programs.next().await);
                begun.push((round, n));
            }
            there[n].as_mut().unwrap().answer("yes").await;
            w.ended(*thing, round + 1).await;
            w.wait(200).await;
            w.send(Up::Close { thing: *thing });
        }
    }
    assert!(begun.iter().all(|it| it.0 < 2), "{begun:?}");
    assert!(programs.none());
    // They are left alone, and none stays for that longer than ten minutes.
    for p in there.iter_mut().flatten() {
        timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays");
    }
}

/// Two minutes out of sight, where it was ten. Windows lets nobody rename a folder in which a program works, so one there. One
/// whose answer nobody has seen has twenty seconds where they come late, for it is back when somebody opens that within half an hour.
#[test]
fn out_of_sight_an_agent_rests_for_two_minutes() {
    let Limits { unseen, fresh, news, .. } = Limits::default();
    assert_eq!(unseen, Duration::from_secs(if cfg!(windows) { 60 } else { 120 }));
    assert_eq!((fresh, news), (Duration::from_secs(20), Duration::from_secs(30 * 60)));
}

/// Twenty seconds and two minutes, for a test.
fn comes_late() -> Limits {
    let (fresh, unseen) = (Duration::from_millis(300), Duration::from_secs(4));
    Limits { fresh, unseen, idle: Duration::from_secs(60), ..Limits::default() }
}

/// An answer that nobody opened before its agent went.
async fn read_late(w: &mut Window, programs: &mut Programs) -> ThingId {
    let (thing, p) = worked(w, programs).await;
    timeout(LONG_ENOUGH, p.events.closed()).await.expect("it rests for who never comes");
    w.ok(Act::Seen { id: thing }).await;
    thing
}

/// Ten sessions are at work and one person goes from one to the next. Where they came too late for the last answer, the next agent
/// would rest for nothing, too, and goes soon. Only one that somebody has read stays for who comes back to it.
#[tokio::test]
async fn an_agent_whose_answer_nobody_has_seen_goes_soon() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let _host = Here::with(folder.path(), &[&a], comes_late());
    let mut w = Window::open(folder.path());
    read_late(&mut w, &mut programs).await;
    // This one came while they looked at it, and that says nothing of when they come to one.
    let (read, reads) = worked(&mut w, &mut programs).await;
    w.ok(Act::Seen { id: read }).await;
    let (_, unread) = worked(&mut w, &mut programs).await;
    timeout(Duration::from_secs(2), unread.events.closed()).await.expect("it rests for who never comes");
    assert!(!reads.events.is_closed(), "whoever read it and comes back finds nobody");
}

/// Somebody answers each within a minute or two. Each agent went after twenty seconds and began again when they came: fourteen starts
/// more in three quarters of an hour, and no program fewer.
#[tokio::test]
async fn an_agent_waits_for_who_is_quick_to_open_its_answer() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let _host = Here::with(folder.path(), &[&a], comes_late());
    let mut w = Window::open(folder.path());
    let (_, p) = worked(&mut w, &mut programs).await;
    w.wait(1_500).await;
    assert!(!p.events.is_closed(), "nobody knows yet when they come");
    read_late(&mut w, &mut programs).await;
    let (quick, _p) = worked(&mut w, &mut programs).await;
    w.wait(1_500).await;
    w.ok(Act::Seen { id: quick }).await;
    let (_, p) = worked(&mut w, &mut programs).await;
    w.wait(1_500).await;
    assert!(!p.events.is_closed(), "it begins anew for each answer that they open");
}

/// Two agents talk to each other, and the person looks at neither. What one says next comes within a minute and opens nothing before,
/// so the other one is there as long as ever.
#[tokio::test]
async fn an_agent_that_another_one_asks_rests_as_long_as_ever() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let _host = Here::by(folder.path(), &[&a], comes_late(), Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let other = read_late(&mut w, &mut programs).await;
    let asks = w.thread_with(pick_of("a")).await;
    w.say(asks, "ask the other one").await;
    let mut it = programs.next().await;
    it.begin().await;
    let mut tools = Tools::of(folder.path(), &it.proof, &it.who).await;
    let ask = json!({"name": "say", "arguments": {"to": short(other.0), "words": "How far are you?"}});
    tools.say("tools/call", ask).await;
    w.until("whether it may", |w| w.asks(asks).len() == 1).await;
    let ask = w.asks(asks)[0].id;
    w.ok(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    let mut p = programs.next().await;
    p.answer("Half of it is done.").await;
    w.until("its answer", |w| w.things[&other].line == "Half of it is done." && !w.busy(other)).await;
    w.wait(1_500).await;
    assert!(!p.is_gone(), "the next question waits for its start");
}

/// Somebody works in six sessions in turn and is back at each within ten minutes. So each stayed for ten, and five others pushed
/// it out before they came: four rested all the time, and nobody ever found one.
#[tokio::test]
async fn one_that_others_push_out_anyway_does_not_stay_for_who_comes_back() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let (unseen, long) = (Duration::from_millis(300), Duration::from_secs(60));
    let _host = Here::with(folder.path(), &[&a], Limits { unseen, idle: long, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let mut all = vec![];
    for _ in 0..6 {
        all.push(worked(&mut w, &mut programs).await.0);
    }
    w.look_at(all[0]).await;
    w.say(all[0], "go on").await;
    let mut p = programs.next().await;
    p.answer("yes").await;
    w.ended(all[0], 2).await;
    w.send(Up::Close { thing: all[0] });
    timeout(LONG_ENOUGH, p.events.closed()).await.expect("it rests for ten minutes, and five others come before");
    // One that is still among the last four when they come stays as ever.
    w.look_at(all[0]).await;
    w.say(all[0], "go on").await;
    let mut p = programs.next().await;
    p.answer("yes").await;
    w.ended(all[0], 3).await;
    w.send(Up::Close { thing: all[0] });
    w.wait(1_500).await;
    assert!(!p.events.is_closed(), "whoever goes to and fro starts it anew each time");
}

/// What it left running has ended, long after anybody looked, and it is about to say what came of it. Claude Code says both, one right
/// after the other, and Nova let it go in between.
#[tokio::test]
async fn an_agent_that_says_that_its_command_has_ended_has_a_while_to_wake() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let (unseen, wakes) = (Duration::from_millis(200), Duration::from_secs(2));
    let _host = Here::with(folder.path(), &[&a], Limits { unseen, wakes, idle: wakes, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "run the tests").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.tell(Event::Left(1, vec!["cargo test".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    w.send(Up::Close { thing });
    w.wait(1_000).await;
    assert!(!p.is_gone(), "it went, and what it started with it");
    p.tell(Event::Left(0, vec![])).await;
    w.wait(500).await;
    assert!(!p.is_gone(), "it went before it could say what came of it");
    p.tell(Event::Began(None)).await;
    p.tell(Event::Words { part: "w".into(), more: "All tests are green.".into() }).await;
    p.tell(Event::Ended(None, Why::Done)).await;
    w.look_at(thing).await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["All tests are green."]);
    w.send(Up::Close { thing });
    timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays though nothing runs");
}

/// Four stay beside those that somebody looks at. They are there for nine of ten messages that found one of five, and three
/// are too few for whoever goes to and fro between four sessions: see `a_day_of_programs`.
#[tokio::test]
async fn four_stay_ready() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
    let _host = Here::with(folder.path(), &[&a], Limits::default());
    let mut w = Window::open(folder.path());
    let mut other = Window::open(folder.path());
    let mut all = vec![worked(&mut w, &mut programs).await];
    other.look_at(all[0].0).await;
    for _ in 0..5 {
        all.push(worked(&mut w, &mut programs).await);
    }
    timeout(Duration::from_secs(5), all[1].1.events.closed()).await.expect("five stay");
    w.wait(300).await;
    let there: Vec<_> = all.iter().map(|(_, p)| !p.events.is_closed()).collect();
    assert_eq!(there, [true, false, true, true, true, true]);
}

/// Each of the seven, as their drivers are: gone after its rest, and back with its own talk before the person sends.
#[tokio::test]
async fn each_of_the_seven_is_back_before_one_sends() {
    let folder = tempfile::tempdir().unwrap();
    let lives = Lives::default();
    let agents = seven(&lives);
    let names: Vec<String> = agents.iter().map(|it| it.name().to_owned()).collect();
    let limits = Limits { unseen: Duration::from_millis(200), spare: || true, ..Limits::default() };
    let _host = here(folder.path(), agents, limits);
    let mut w = Window::open(folder.path());
    let begun = |agent: &str| lives.lock().unwrap().iter().filter(|it| it.agent == agent).count();
    let there = |agent: &str| lives.lock().unwrap().iter().any(|it| it.agent == agent && it.gone.is_none());
    for agent in &names {
        let thing = w.thread_with(pick_of(agent)).await;
        w.say(thing, "what is this").await;
        w.ended(thing, 1).await;
        w.send(Up::Close { thing });
        w.until("it goes", |_| !there(agent)).await;
        w.look_at(thing).await;
        let workspace = w.things[&thing].workspace;
        w.send(Up::Soon(Some(Soon { thing, workspace, pick: pick_of(agent) })));
        w.until(&format!("{agent} is back"), |_| there(agent)).await;
        w.say(thing, "and this").await;
        w.ended(thing, 2).await;
        assert_eq!((begun(agent), w.words(thing).len()), (2, 2), "{agent}");
        assert!(lives.lock().unwrap().iter().rfind(|it| it.agent == *agent).unwrap().resumed, "{agent} forgot it");
    }
}

/// It speaks as OpenCode does, starts the servers that it is given, and each of those starts another a while later, as `npx`
/// does. Who began writes its number down.
const MADE: &str = r#"
const fs = require("fs"), path = require("path"), child = require("child_process");
const [what] = process.argv.slice(2), began = () => fs.appendFileSync(path.join(__dirname, "began"), what + " " + process.pid + "\n");
if (what === "tools") {
  process.stdin.resume().on("end", () => process.exit());
  setTimeout(() => { child.spawn(process.execPath, ["-e", "setTimeout(() => {}, 60000)"], { stdio: "ignore", windowsHide: true }); began(); }, 500);
} else if (what === "acp") {
  const say = (it) => console.log(JSON.stringify({ jsonrpc: "2.0", ...it }));
  const tells = (update) => say({ method: "session/update", params: { sessionId: "s", update } });
  require("readline").createInterface({ input: process.stdin }).on("close", () => process.exit()).on("line", (line) => {
    const { id, method, params } = JSON.parse(line);
    if (method === "initialize") say({ id, result: { protocolVersion: 1, agentInfo: { version: "1.0.0" }, agentCapabilities: { loadSession: true } } });
    if (method === "session/new" || method === "session/load") {
      for (const it of params.mcpServers) child.spawn(it.command, it.args, { stdio: ["pipe", "ignore", "ignore"], windowsHide: true, env: { ...process.env, ...Object.fromEntries(it.env.map((it) => [it.name, it.value])) } });
      say({ id, result: { sessionId: "s" } });
    }
    if (method !== "session/prompt") return;
    // Nova starts one, too, that only says how it is.
    began();
    // A shell that is over by now started one that has a session of its own.
    const goes = path.join(__dirname, "goes-on"), waits = `setInterval(() => fs.existsSync(${JSON.stringify(goes)}) || process.exit(), 50)`;
    const starts = `require("child_process").spawn(process.execPath, ["-e", ${JSON.stringify('const fs = require("fs"); ' + waits)}], { detached: true, stdio: "ignore", windowsHide: true }).unref()`;
    child.execFileSync(process.execPath, ["-e", params.prompt.at(-1).text === "serve it" ? starts : ""], { windowsHide: true });
    tells({ sessionUpdate: "tool_call", toolCallId: "c" + id, title: "ls", kind: "execute", status: "completed", rawInput: { command: "ls" } });
    tells({ sessionUpdate: "agent_message_chunk", content: { type: "text", text: "Done." } });
    say({ id, result: { stopReason: "end_turn" } });
  });
}
"#;

/// An engine with this agent and its real driver.
fn made(folder: &Path, limits: Limits) -> (nova_host::Within, Window) {
    let script = folder.join("made.js");
    std::fs::write(&script, MADE).unwrap();
    let script = script.display().to_string();
    let args = |what: &str| vec![script.clone(), what.to_owned()];
    let made = nova_agents::Acp {
        name: "made".into(),
        label: "Made".into(),
        program: "node".into(),
        args: args("acp"),
        held: None,
    };
    let options = nova_host::Options {
        folder: folder.join("nova"),
        name: "Here".into(),
        agents: vec![Arc::new(made)],
        limits,
        tools: Some(("node".into(), args("tools"))),
        outside: vec![],
        keys: None,
    };
    let at = options.folder.clone();
    (nova_host::Within::new(options, None), Window::open(&at))
}

/// The programs that were spoken to, or its servers, by their numbers.
fn began(folder: &Path, what: &str) -> Vec<u32> {
    let all = std::fs::read_to_string(folder.join("began")).unwrap();
    all.lines().filter_map(|it| it.strip_prefix(what)?.trim().parse().ok()).collect()
}

fn is_there(id: u32) -> bool {
    nova_agents::runs::born(id).is_some()
}

/// What it left running began a session of its own and is a child of a child. While that is there, so is the agent.
#[tokio::test]
async fn a_command_far_below_an_agent_keeps_it() {
    let folder = tempfile::tempdir().unwrap();
    let ms = Duration::from_millis;
    let limits = Limits { unseen: ms(300), wakes: ms(300), again: ms(300), ..Limits::default() };
    let (_host, mut w) = made(folder.path(), limits);
    std::fs::write(folder.path().join("goes-on"), "").unwrap();
    let mut all = vec![];
    for text in ["serve it", "list them"] {
        let thing = w.thread_with(pick_of("made")).await;
        w.say(thing, text).await;
        w.ended(thing, 1).await;
        w.send(Up::Close { thing });
        all.push(*began(folder.path(), "acp").last().unwrap());
    }
    let end = Instant::now() + LONG_ENOUGH;
    while is_there(all[1]) {
        assert!(Instant::now() < end, "the one that left nothing stays");
        w.wait(50).await;
    }
    w.wait(1_500).await;
    assert!(is_there(all[0]), "it went, and its server with it");
    std::fs::remove_file(folder.path().join("goes-on")).unwrap();
    let end = Instant::now() + LONG_ENOUGH;
    while is_there(all[0]) {
        assert!(Instant::now() < end, "it stays though that has ended");
        w.wait(100).await;
    }
}

/// With a real program and the real driver: the servers that it keeps for itself are nothing that it left running.
#[tokio::test]
async fn the_servers_of_an_agent_do_not_keep_it() {
    let folder = tempfile::tempdir().unwrap();
    let limits = Limits { ready: 5, wakes: Duration::from_millis(300), ..Limits::default() };
    let (_host, mut w) = made(folder.path(), limits);
    let mut all = vec![];
    for _ in 0..7 {
        let thing = w.thread_with(pick_of("made")).await;
        w.say(thing, "list them").await;
        w.ended(thing, 1).await;
        assert_eq!(w.words(thing), ["Done."]);
        all.push((thing, *began(folder.path(), "acp").last().unwrap()));
    }
    let end = Instant::now() + LONG_ENOUGH;
    while began(folder.path(), "tools").len() < 7 {
        assert!(Instant::now() < end, "its servers never started more");
        w.wait(100).await;
    }
    all.iter().for_each(|(thing, _)| w.send(Up::Close { thing: *thing }));
    let there = || all.iter().map(|(_, id)| is_there(*id)).collect::<Vec<_>>();
    let end = Instant::now() + LONG_ENOUGH;
    while there() != [false, false, true, true, true, true, true] {
        assert!(Instant::now() < end, "{:?}", there());
        w.wait(100).await;
    }
    // Whoever comes back goes on in the same talk.
    w.look_at(all[0].0).await;
    w.say(all[0].0, "once more").await;
    w.ended(all[0].0, 2).await;
    assert_eq!(w.words(all[0].0), ["Done.", "Done."]);
}

/// An agent stays as long as what it started runs, and has a while to say what came of it.
#[tokio::test]
async fn an_agent_rests_as_long_as_what_it_started_runs() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let (idle, wakes) = (Duration::from_millis(500), Duration::from_secs(2));
    let _host = Here::with(folder.path(), &[&a], Limits { idle, wakes, again: idle, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "run the tests").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let runs = runs_for(thing, folder.path());
    let call = Call { tool: Tool::Run, target: "cargo test".into(), state: CallState::Done, ..Call::default() };
    p.tell(Event::Call { part: "c".into(), call }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    w.wait(3_000).await;
    assert!(!p.is_gone(), "it went, and what it started with it");
    drop(runs);
    w.wait(800).await;
    p.tell(Event::Began(None)).await;
    p.tell(Event::Words { part: "w".into(), more: "All tests are green.".into() }).await;
    p.tell(Event::Ended(None, Why::Done)).await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["All tests are green."]);
    timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays though nothing runs");
}

/// OMP tells of its helpers only. "Nothing goes on" is then no word about its commands, and a long one ended with it.
#[tokio::test]
async fn an_agent_that_tells_only_of_helpers_stays_for_its_command() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("helpers only", Duration::ZERO, true);
    let idle = Duration::from_millis(500);
    let _host = Here::with(folder.path(), &[&a], Limits { idle, wakes: idle, again: idle, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("helpers only")).await;
    w.say(thing, "run the tests").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let runs = runs_for(thing, folder.path());
    let call = Call { tool: Tool::Run, target: "cargo test".into(), state: CallState::Done, ..Call::default() };
    p.tell(Event::Call { part: "c".into(), call }).await;
    p.tell(Event::Left(1, vec!["Reads the till".into()])).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    p.tell(Event::Left(0, vec![])).await;
    w.wait(3_000).await;
    assert!(!p.is_gone(), "it went, and what it started with it");
    drop(runs);
    timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays though nothing runs");
}

/// Nova's own update waited for them, too, for up to ten minutes.
#[tokio::test]
async fn an_update_does_not_wait_for_an_agent_that_does_not_say_what_it_left() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::with("a", Duration::ZERO, false);
    let wakes = Duration::from_millis(300);
    let _host = Here::with(folder.path(), &[&a], Limits { wakes, again: wakes, ..Limits::default() });
    let mut w = Window::open(folder.path());
    let (runs, p) = worked(&mut w, &mut programs).await;
    let still = runs_for(runs, folder.path());
    let (_, over) = worked(&mut w, &mut programs).await;
    let newer = folder.path().join("newer");
    std::fs::write(&newer, "another program").unwrap();
    let mut asks = Asks::of(folder.path(), &newer).await;
    asks.until(Stays::Until { threads: 1, terminals: 0 }).await;
    assert!(over.events.is_closed() && !p.events.is_closed(), "what still runs is not cut off");
    drop(still);
    asks.until(Stays::Leaves).await;
}

/// Ten sessions answer one after the other, the person looks at none of them any more, and nothing runs on. A minute is 200 ms.
/// "Before" is ten minutes out of sight and five that stay ready.
/// `cargo nextest run -p nova-host --run-ignored all -E 'test(ten_agents_at_rest)' --no-capture` prints how many programs
/// are there so long after the last answer: 5 for ten minutes before, and 4 for two minutes now.
#[tokio::test]
#[ignore = "a measurement, of ten seconds"]
async fn ten_agents_at_rest() {
    const MINUTE: Duration = Duration::from_millis(200);
    let real = Limits::default();
    println!("| minutes after the last answer | 0 | 1 | 3 | 5 | 9 | 11 |");
    for (name, unseen, ready) in [("before", 10, 5), ("now", 2, real.ready)] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
        let idle = real.idle.mul_f64(MINUTE.as_secs_f64() / 60.0);
        let limits = Limits { unseen: MINUTE * unseen, idle, ready, spare: || true, ..Limits::default() };
        let _host = Here::with(folder.path(), &[&a], limits);
        let mut w = Window::open(folder.path());
        let mut all = vec![];
        for _ in 0..10 {
            all.push(worked(&mut w, &mut programs).await);
        }
        w.send(Up::Close { thing: all[9].0 });
        let since = Instant::now();
        let mut counts = vec![];
        for minutes in [0.3, 1.0, 3.0, 5.0, 9.0, 11.0] {
            tokio::time::sleep_until((since + MINUTE.mul_f64(minutes)).into()).await;
            counts.push(all.iter().filter(|(_, p)| !p.events.is_closed()).count().to_string());
        }
        println!("| {name} | {} |", counts.join(" | "));
    }
}

/// A made-up day in which a minute is 40 ms: 30 sessions of seven agents, each worked in for half an hour and some come back
/// to later, two windows and a phone that show one session each. On a calm day a session begins every 14 minutes, on a full
/// one every 3. The third is a person who goes to and fro between four sessions, two or three minutes with each, for two
/// hours. They open a talk, read for half a minute and write. Helpers are not in it: their programs go as soon as they are done.
/// `cargo nextest run -p nova-host --run-ignored all -E 'test(a_day_of_programs)' --no-capture` prints how many programs live
/// and why. Each has a program with Nova's tools beside it, and the servers that its person gave it.
/// "Before" is ten minutes out of sight and nothing before Enter, as it was on a Mac and Linux.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, of two minutes"]
async fn a_day_of_programs() {
    const MINUTE: Duration = Duration::from_millis(40);
    println!(
        "| day | out of sight | stay ready | agent | programs begun | of them for an old talk | rest for, on average | at most |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    let real = Limits::default();
    let mut sums = vec![];
    let mut all = vec![];
    for (day_is, minutes_long) in [("calm", 480), ("full", 210), ("to and fro", 150)] {
        all.extend(
            [(10, 5), (2, 5), (2, 4), (2, 3), (2, 2)].map(|(unseen, ready)| (day_is, minutes_long, unseen, ready)),
        );
    }
    all.extend([10, 2].map(|unseen| ("full, memory is short", 210, unseen, if unseen == 2 { real.ready } else { 5 })));
    for (day_is, minutes_long, unseen, ready) in all {
        let folder = tempfile::tempdir().unwrap();
        let lives = Lives::default();
        let agents = seven(&lives);
        let names: Vec<String> = agents.iter().map(|it| it.name().to_owned()).collect();
        assert_eq!(names.len(), 7, "{names:?}");
        let scaled = |it: Duration| it.mul_f64(MINUTE.as_secs_f64() / 60.0);
        let limits = Limits {
            ready,
            idle: scaled(real.idle),
            unseen: MINUTE * unseen,
            fresh: scaled(real.fresh),
            news: scaled(real.news),
            passes: scaled(real.passes),
            inside: scaled(real.inside),
            soon: scaled(real.soon),
            wakes: scaled(real.wakes),
            short: if day_is.contains("short") { |_| true } else { |_| false },
            tight: scaled(real.tight),
            again: scaled(real.again),
            spare: || true,
            helpers: |_, _| Some(8),
            ..real
        };
        let _host = here(folder.path(), agents, limits);
        let mut windows = [(); 3].map(|()| Window::open(folder.path()));
        let mut shown: [Option<ThingId>; 3] = [None; 3];
        let mut sessions = vec![];
        for n in 0..30 {
            let thing = windows[0].thread_with(pick_of(&names[n % 7])).await;
            windows[0].send(Up::Close { thing });
            sessions.push(thing);
        }
        let began = Instant::now();
        let mut alive: Vec<(usize, usize)> = vec![];
        let day = day(day_is);
        let later = later(&day);
        let mut next = day.into_iter().peekable();
        let (mut found, mut known) = (0, std::collections::HashSet::new());
        for minute in 0..minutes_long {
            while let Some((_, n, words)) = next.next_if(|it| it.0 <= minute) {
                // The person looks at the one they write to. The phone and the other window stay behind.
                let at = [0, 0, 1, 0, 0, 2][minute as usize % 6];
                if let Some(old) = shown[at].replace(sessions[n]) {
                    windows[at].send(Up::Close { thing: old });
                }
                windows[at].send(Up::Open { thing: sessions[n], since: None, last: 100 });
                windows[at].ok(Act::Seen { id: sessions[n] }).await;
                tokio::time::sleep(MINUTE / 2).await;
                let of = sessions[n].to_string();
                let is_there = |it: &Life| it.of.as_ref() == Some(&of) && it.gone.is_none();
                found += usize::from(!known.insert(n) && lives.lock().unwrap().iter().any(is_there));
                windows[at].say(sessions[n], words).await;
            }
            tokio::time::sleep_until((began + MINUTE * (minute + 1)).into()).await;
            let all = lives.lock().unwrap();
            let there = all.iter().filter(|it| it.gone.is_none());
            alive.push((there.clone().count(), there.filter(|it| it.rests.elapsed() > MINUTE).count()));
        }
        let all = lives.lock().unwrap();
        let minutes = |it: Duration| it.as_secs_f64() / MINUTE.as_secs_f64();
        let mut by: BTreeMap<&str, Vec<&Life>> = BTreeMap::new();
        all.iter().for_each(|it| by.entry(&it.agent).or_default().push(it));
        for (agent, all) in by {
            let rested: Vec<_> =
                all.iter().filter_map(|it| Some(minutes(it.gone?.saturating_duration_since(it.rests)))).collect();
            println!(
                "| {day_is} | {unseen} min | {ready} | {agent} | {} | {} | {:.1} min | {:.1} min |",
                all.len(),
                all.iter().filter(|it| it.resumed).count(),
                rested.iter().sum::<f64>() / rested.len().max(1) as f64,
                rested.iter().copied().fold(0.0, f64::max),
            );
        }
        let sum = |of: fn(&(usize, usize)) -> usize| alive.iter().map(of).sum::<usize>() as f64 / alive.len() as f64;
        sums.push(format!(
            "| {day_is} | {unseen} min | {ready} | {} | {:.1} | {} | {:.1} | {} of {later} |",
            all.len(),
            sum(|it| it.0),
            alive.iter().map(|it| it.0).max().unwrap_or_default(),
            sum(|it| it.1),
            found,
        ));
    }
    println!(
        "\n| day | out of sight | stay ready | programs begun | there on average | at most | at rest on average | later messages that found theirs there |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    sums.iter().for_each(|it| println!("{it}"));
    println!(
        "\nHow often the one that is wanted next would be among those that rest, when so many stay for so long:\n"
    );
    println!("| day | out of sight | 1 | 2 | 3 | 4 | 5 | 6 | 8 |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for day_is in ["calm", "full", "to and fro"] {
        for most in [2, 10, u32::MAX] {
            let day = day(day_is);
            let found = |stay: usize| {
                let there = |at: usize| {
                    let (minute, n, _) = day[at];
                    let Some(last) = day[..at].iter().rposition(|it| it.1 == n) else { return false };
                    let others: std::collections::HashSet<_> = day[last + 1..at].iter().map(|it| it.1).collect();
                    others.len() < stay && minute - day[last].0 <= most
                };
                (0..day.len()).filter(|at| there(*at)).count()
            };
            let all = [1, 2, 3, 4, 5, 6, 8].map(|it| found(it).to_string()).join(" | ");
            let most = if most == u32::MAX { "no end".into() } else { format!("{most} min") };
            println!("| {day_is}, {} later messages | {most} | {all} |", later(&day));
        }
    }
}

/// Who is worked with in which minute: each session four times within half an hour, two others in between, and every third
/// once more an hour later.
fn day(is: &str) -> Vec<(u32, usize, &'static str)> {
    if is == "to and fro" {
        return (0..48).map(|n| (n * 5 / 2, n as usize % 4, "test it")).collect();
    }
    let apart = if is == "calm" { 14 } else { 3 };
    let mut day = vec![];
    for n in 0..30 {
        let from = apart * n as u32;
        let words = |turn: u32| match (n % 10, turn) {
            (4, 3) => "serve it",
            (_, 0) => "what is this",
            _ => "test it",
        };
        day.extend((0..4).map(|turn| (from + turn * 9, n, words(turn))));
        day.extend((n % 3 == 0).then_some((from + 27 + 60, n, "test it")));
    }
    day.sort_unstable();
    day
}

/// How many messages of a day go to a session that has an agent already.
fn later(day: &[(u32, usize, &str)]) -> usize {
    day.len() - day.iter().map(|it| it.1).collect::<std::collections::HashSet<_>>().len()
}

/// Somebody comes back to a session whose agent has gone, types for two seconds and sends. "Before" is without a word to the
/// engine while they type. `cargo nextest run -p nova-host --run-ignored all -E 'test(how_long_one_waits)' --no-capture`
#[tokio::test]
#[ignore = "a measurement, of half a minute"]
async fn how_long_one_waits_for_an_agent_that_had_gone() {
    println!("| its start takes | from Enter until it hears, before | now |");
    println!("|---|---|---|");
    for start in [100, 1_000, 3_000] {
        let mut took = vec![];
        for writes in [false, true] {
            let folder = tempfile::tempdir().unwrap();
            let (a, mut programs) = Puppet::with("a", Duration::ZERO, true);
            let limits = Limits { unseen: Duration::from_millis(200), spare: || true, ..Limits::default() };
            let _host = Here::with(folder.path(), &[&a], limits);
            let mut w = Window::open(folder.path());
            let (thing, p) = worked(&mut w, &mut programs).await;
            timeout(LONG_ENOUGH, p.events.closed()).await.expect("it stays");
            w.look_at(thing).await;
            a.slow.store(start, SeqCst);
            if writes {
                let workspace = w.things[&thing].workspace;
                w.send(Up::Soon(Some(Soon { thing, workspace, pick: pick_of("a") })));
            }
            w.wait(2_000).await;
            let since = Instant::now();
            w.say(thing, "and now?").await;
            programs.next().await.hear().await;
            took.push(since.elapsed().as_millis());
        }
        println!("| {start} ms | {} ms | {} ms |", took[0], took[1]);
    }
}
