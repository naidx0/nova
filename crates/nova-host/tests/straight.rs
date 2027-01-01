//! Words go into the talk as they come, and the loop of a session has nothing to do with most of them. For each of the seven,
//! through its real driver and its pretend program: what is in the talk is the same as ever, and comes no later.
#![allow(clippy::unwrap_used)]

use crate::{
    desk::{puppet::pick_of, *},
    now::{SEVEN, agent, program},
};
use nova_host::{HEARD, Limits, Options, STRAIGHT, Within};
use nova_model::*;
use std::{sync::atomic::Ordering::SeqCst, time::Duration};

pub struct Here {
    pub home: tempfile::TempDir,
    pub host: Within,
    pub w: Window,
    pub thing: ThingId,
}

/// A session with this agent, that one looks at.
pub async fn with(name: &str, limits: Limits) -> Here {
    let home = tempfile::tempdir().unwrap();
    nova_agents::process::lives_in(std::env::temp_dir().join("nova agents no home"));
    let (_, of) = SEVEN.iter().find(|it| it.0 == name).unwrap();
    let file = program(of, home.path());
    let options = Options {
        folder: home.path().join("nova"),
        name: "Here".into(),
        agents: vec![agent(name, file.clone())],
        limits,
        // With them it has the session's mark, by which its program is known.
        tools: Some(("nova".into(), vec!["mcp".into()])),
        outside: vec![],
        keys: None,
    };
    let host = Within::new(options, None);
    let mut w = Window::open(&home.path().join("nova"));
    // OpenCode counts only when somebody added it.
    w.ok(Act::Program { agent: name.into(), file: Some(file.display().to_string()) }).await;
    let thing = w.thread_with(pick_of(name)).await;
    w.look_at(thing).await;
    Here { home, host, w, thing }
}

fn numbers(to: usize) -> String {
    (1..=to).map(|n| format!("{n} ")).collect()
}

/// Their numbers stand in the talk as they were said, each once.
fn said(w: &Window, thing: ThingId) -> String {
    w.words(thing).concat()
}

async fn all_at_once<F: Future<Output = ()>>(one: impl Fn(&'static str) -> F) {
    let [a, b, c, d, e, f, g] = SEVEN.map(|it| one(it.0));
    tokio::join!(a, b, c, d, e, f, g);
}

/// A piece of words cost four hands and as many clocks, 130 times a second with six agents: that was most of what the engine did.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn words_that_go_on_go_into_the_talk_without_the_loop_of_the_session() {
    for (name, _) in SEVEN {
        let Here { mut w, thing, home: _home, host: _host } = with(name, Limits::default()).await;
        let before = HEARD.load(SeqCst);
        w.say(thing, "type 300").await;
        w.ended(thing, 1).await;
        assert_eq!(said(&w, thing), numbers(300), "{name}");
        let heard = HEARD.load(SeqCst) - before;
        println!("{name}: {heard} things came to the loop of the session with 300 pieces of words");
        assert!(heard < 60, "{name}: {heard} things came to the loop of the session with 300 pieces of words");
    }
}

/// Each piece lies in a small file beside the big one, where a kill does not take it. The big one had the whole answer written
/// into it again each second all the same: with thirty agents a fifth of all that went to the disk.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn while_an_answer_goes_on_the_big_file_is_left_alone() {
    let Here { home, mut w, thing, host: _host } = with("claude", Limits::default()).await;
    // What was written last, as somebody hears it who opens the talk.
    let last = async || {
        let mut raw = Raw::open(&home.path().join("nova")).await;
        raw.say(&Up::Open { thing, since: None, last: 1 });
        loop {
            if let Down::Items { rev, .. } = raw.hear().await {
                return rev;
            }
        }
    };
    w.say(thing, "type 3000").await;
    w.until("it speaks", |w| said(w, thing).contains("50 ")).await;
    let (before, had) = (last().await, said(&w, thing).len());
    w.wait(4_000).await;
    let changes = last().await - before;
    assert!(w.busy(thing) && said(&w, thing).len() > had + 100, "it does not go on");
    assert!(changes < 2, "{changes} changes to the big file while only words came");
}

/// What the person says meanwhile gets in between, and the words before and behind it stay whole.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_said_in_the_middle_of_words_loses_none_of_them() {
    all_at_once(|name| async move {
        let Here { mut w, thing, home: _home, host: _host } = with(name, Limits::default()).await;
        w.say(thing, "type 300").await;
        w.until("it speaks", |w| said(w, thing).contains("50 ")).await;
        w.say(thing, "hello").await;
        w.until("both are over", |w| !w.busy(thing) && w.all(thing).any(|it| said_by(it) == Some("hello"))).await;
        w.until("all of it is there", |w| said(w, thing).starts_with(&numbers(300))).await;
    })
    .await;
}

fn said_by(it: &Item) -> Option<&str> {
    if let Body::Said(Said { text, sent: Sent::Taken, .. }) = &it.body { Some(text) } else { None }
}

/// After "Stop" nothing is said any more, and what stands there is a beginning of what was said.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_in_the_middle_of_words_ends_them() {
    all_at_once(|name| async move {
        let Here { mut w, thing, home: _home, host: _host } = with(name, Limits::default()).await;
        w.say(thing, "type 3000").await;
        w.until("it speaks", |w| said(w, thing).contains("50 ")).await;
        w.ok(Act::Stop { thing }).await;
        w.ended(thing, 1).await;
        w.assert_closed(thing);
        let there = said(&w, thing);
        assert!(numbers(3000).starts_with(&there), "{name}: {there}");
        w.wait(300).await;
        assert_eq!(said(&w, thing), there, "{name} was stopped");
    })
    .await;
}

/// It says something all the time, so it is not silent, whichever way its words go. And its session was busy until just now.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_speaks_for_longer_than_one_may_be_silent_goes_on_and_shows_it() {
    let limits = || Limits { quiet: Duration::from_millis(700), ..Limits::default() };
    all_at_once(|name| async move {
        let Here { mut w, thing, home: _home, host: _host } = with(name, limits()).await;
        w.say(thing, "type 500").await;
        w.ended(thing, 1).await;
        assert_eq!(w.ends(thing), [Why::Done], "{name}");
        assert_eq!(said(&w, thing), numbers(500), "{name}");
    })
    .await;
}

/// The words are on the disk before anybody sees them, whichever way they went.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whatever_a_window_has_seen_is_kept() {
    all_at_once(|name| async move {
        let Here { home, mut w, thing, host: _host } = with(name, Limits::default()).await;
        w.say(thing, "type 600").await;
        for much in ["20 ", "101 ", "333 "] {
            w.until("it speaks", |w| said(w, thing).contains(much)).await;
            let seen = said(&w, thing);
            // What an engine finds that begins now, after this one was killed.
            let copy = tempfile::tempdir().unwrap();
            for file in std::fs::read_dir(home.path().join("nova")).unwrap().flatten() {
                if file.file_name().to_string_lossy().starts_with("nova.db") {
                    std::fs::copy(file.path(), copy.path().join(file.file_name())).unwrap();
                }
            }
            let store = nova_store::Store::open(&copy.path().join("nova.db")).unwrap();
            let kept = store.open_thread(thing, 0, None, 1_000).unwrap();
            let kept: String = kept
                .iter()
                .filter_map(|it| if let Body::Words { text, .. } = &it.body { Some(&**text) } else { None })
                .collect();
            assert!(kept.starts_with(&seen), "{name}: {} bytes seen, {} kept", seen.len(), kept.len());
        }
        w.ended(thing, 1).await;
    })
    .await;
}

/// What a window is told of a talk: words, thoughts, steps, a question and the end, with nothing between them.
async fn told(name: &'static str) -> Vec<String> {
    let Here { mut w, thing, home: _home, host: _host } = with(name, Limits::default()).await;
    w.say(thing, "rounds 10").await;
    let asks = |w: &Window| {
        w.all(thing).find_map(|it| match &it.body {
            Body::Ask(ask) if ask.state == AskState::Open => Some(ask.id),
            _ => None,
        })
    };
    w.until("it asks", |w| asks(w).is_some() || !w.busy(thing)).await;
    if let Some(ask) = asks(&w) {
        w.ok(Act::Answer { ask, answer: Answer::Allow }).await;
    }
    w.ended(thing, 1).await;
    w.told
}

/// Both ways side by side: the same pieces in the same order, and no piece on the wrong side of a step, a question or the end.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_window_is_told_the_same_whichever_way_the_words_go() {
    for (name, _) in SEVEN {
        STRAIGHT.store(false, SeqCst);
        let before = HEARD.load(SeqCst);
        let long = told(name).await;
        let between = HEARD.load(SeqCst);
        STRAIGHT.store(true, SeqCst);
        let short = told(name).await;
        let (all, few) = (between - before, HEARD.load(SeqCst) - between);
        println!("{name}: {} lines, {all} things to the loop the long way, {few} the short one", long.len());
        assert!(long.len() > 1_000, "{name}: {long:?}");
        assert!(few < all * 2 / 3, "{name}: {few} of {all} still went the long way");
        let other = long.iter().zip(&short).position(|(a, b)| a != b).unwrap_or(long.len().min(short.len()));
        let around = |it: &[String]| it[other.saturating_sub(3)..(other + 4).min(it.len())].join("\n  ");
        assert!(long == short, "{name}, line {other}:\n  {}\nbut the short way:\n  {}", around(&long), around(&short));
    }
}
