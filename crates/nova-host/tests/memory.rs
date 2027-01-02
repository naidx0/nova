//! How full the memory of an agent is, with what, and "Compact memory".
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;

const SHORTENED: &str = "The agent has shortened its memory. Of what stands above it knows only a summary now.";

async fn desk() -> (tempfile::TempDir, Engine, Window, ThingId) {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.look_at(thing).await;
    (folder, host, w, thing)
}

fn used(w: &Window, thing: ThingId) -> Option<u64> {
    w.thing(thing).fill.map(|fill| fill.used)
}

/// How often the agent was told to.
fn asked(folder: &tempfile::TempDir) -> usize {
    told(folder.path()).iter().filter(|line| *line == "say shorten").count()
}

#[tokio::test]
async fn it_shows_in_the_middle_of_a_long_turn_and_after_a_restart() {
    let (_folder, mut host, mut w, thing) = desk().await;
    assert_eq!(w.thing(thing).fill, None, "nobody has said anything yet");
    w.say(thing, "full 62\nwait").await;
    w.until("how full it is", |w| used(w, thing) == Some(124_000)).await;
    assert!(w.busy(thing));
    let fill = w.thing(thing).fill.unwrap();
    let parts = fill.parts.unwrap();
    assert_eq!(parts.talk + parts.files.unwrap() + parts.tools, fill.used);
    assert_eq!((fill.all, fill.shortens_at, fill.shortened), (200_000, Some(160_000), 0));
    host.kill_and_start();
    w.until("it was cut off", |w| !w.busy(thing)).await;
    assert_eq!(w.thing(thing).fill, Some(fill), "that is what it said last");
}

/// The engine may look for the next message right after the press, most of all when it has just started and learned what
/// the agent can do. There is none, and that put the thread to rest: a second press counted, too.
#[tokio::test]
async fn a_press_is_not_forgotten_when_the_engine_looks_for_messages() {
    for round in 0..16 {
        let (folder, _host, mut w, thing) = desk().await;
        let mut other = Window::open(folder.path());
        w.say(thing, "full 62\nsay It is all there").await;
        w.ended(thing, 1).await;
        let (one, two) = tokio::join!(w.act(Act::Shorten { thing }), other.act(Act::Shorten { thing }));
        assert_ne!(one == Outcome::Ok, two == Outcome::Ok, "round {round}: {one:?} {two:?}");
    }
}

#[tokio::test]
async fn a_press_makes_it_shorter_once_and_the_thread_rests_as_before() {
    let (folder, _host, mut w, thing) = desk().await;
    w.say(thing, "full 62\nsay It is all there").await;
    w.ended(thing, 1).await;
    let mut other = Window::open(folder.path());
    other.until("the session", |w| w.things.contains_key(&thing) && used(w, thing).is_some()).await;
    // On two devices at once: what comes second is refused.
    let (one, two) = tokio::join!(w.act(Act::Shorten { thing }), other.act(Act::Shorten { thing }));
    let ok = [&one, &two].iter().filter(|it| ***it == Outcome::Ok).count();
    assert_eq!(ok, 1, "{one:?} {two:?}");
    w.until("it is shorter", |w| used(w, thing) == Some(12_400)).await;
    w.until("it rests", |w| !w.busy(thing)).await;
    w.wait(300).await;
    assert_eq!((w.thing(thing).fill.unwrap().shortened, asked(&folder)), (1, 1));
    assert_eq!(w.notes(thing), [SHORTENED]);
    // It was no turn: what the agent said last is still what stands in the list.
    let it = w.thing(thing);
    assert_eq!((&*it.line, &it.mark, w.ends(thing).len()), ("It is all there", &Mark::Seen, 1));
    // The talk goes on in the same program.
    w.say(thing, "say Here").await;
    w.ended(thing, 2).await;
    assert_eq!(told(folder.path()).iter().filter(|line| line.starts_with("start ")).count(), 1);
}

#[tokio::test]
async fn one_that_does_not_look_how_full_it_is_now_gives_no_new_size() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "full 90\nshorten unseen\nsay And on").await;
    w.ended(thing, 1).await;
    assert_eq!(w.notes(thing), [SHORTENED]);
    let sizes =
        w.all(thing).find_map(|it| if let Body::Compacted(it) = &it.body { Some((it.was, it.now)) } else { None });
    assert_eq!(sizes, Some((Some(180_000), None)));
}

/// How small it got and how full it was, of the only time.
fn sizes(w: &Window, thing: ThingId) -> (Option<u64>, Option<u64>) {
    let all =
        w.all(thing).filter_map(|it| if let Body::Compacted(it) = &it.body { Some((it.was, it.now)) } else { None });
    let all: Vec<_> = all.collect();
    assert_eq!(all.len(), 1, "{all:?}");
    all[0]
}

/// Oh My Pi says it only when it is asked, and its next step can begin before that answer is there.
#[tokio::test]
async fn how_small_it_got_is_said_also_when_a_step_came_before_that() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "full 90\nshorten late\nrun npm test\nmeasured\nran npm test").await;
    w.ended(thing, 1).await;
    assert_eq!(sizes(&w, thing), (Some(180_000), Some(18_000)));
}

/// An answer that holds less says nothing of how small the memory got before.
#[tokio::test]
async fn what_it_holds_later_is_not_how_small_it_got() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "full 90\nshorten unseen\nfull 50").await;
    w.ended(thing, 1).await;
    assert_eq!(used(&w, thing), Some(100_000));
    assert_eq!(sizes(&w, thing), (Some(180_000), None));
}

#[tokio::test]
async fn what_it_cannot_do_it_says_and_nobody_has_to_help() {
    let (_folder, _host, mut w, thing) = desk().await;
    assert_eq!(w.no(Act::Shorten { thing }).await, NoCode::Late, "nothing was said yet");
    w.say(thing, "say Hello\nwait").await;
    w.until("it works", |w| w.words(thing) == ["Hello"]).await;
    assert_eq!(w.no(Act::Shorten { thing }).await, NoCode::Late, "it is at work");
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 1).await;
    w.say(thing, "say Hello again").await;
    w.ended(thing, 2).await;
    w.ok(Act::Shorten { thing }).await;
    w.until("why not", |w| !w.notes(thing).is_empty() && !w.busy(thing)).await;
    assert_eq!(w.notes(thing), ["Couldn't compact memory: There is too little in it."]);
    let it = w.thing(thing);
    assert_eq!((&*it.line, &it.mark, it.fill.unwrap().shortened), ("Hello again", &Mark::Seen, 0));
    assert!(w.decisions.iter().all(|it| it.state != Decided::Open), "{:?}", w.decisions);
}

#[tokio::test]
async fn when_it_does_so_by_itself_that_counts_too() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "full 90\nshorten\nsay And on\nfull 80\nshorten").await;
    w.ended(thing, 1).await;
    let fill = w.thing(thing).fill.unwrap();
    assert_eq!((fill.used, fill.shortened), (16_000, 2));
    assert_eq!(w.notes(thing), [SHORTENED, SHORTENED]);
}

/// The line in the talk says it with what stands here. Whoever has an older window reads the sentence of before.
#[tokio::test]
async fn what_changed_and_what_it_still_knows_stand_with_it() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "full 90\nshorten They said hello.\nsay And on\nfull 80\nshorten unseen").await;
    w.ended(thing, 1).await;
    let all: Vec<_> = w.all(thing).map(|it| serde_json::to_value(it).unwrap()).collect();
    let all: Vec<_> = all.iter().filter(|it| it["body"]["note"] == SHORTENED).map(|it| &it["compacted"]).collect();
    let first = serde_json::json!({"was": 180_000, "now": 18_000, "says": "They said hello."});
    assert_eq!(all, [&first, &serde_json::json!({"was": 160_000})], "nobody knows how small the second one is");
}

/// It said "Waiting for the model" as soon as its program was told, and nothing at all when it did so in its work.
#[tokio::test]
async fn while_it_does_so_the_line_says_it() {
    let (folder, _host, mut w, thing) = desk().await;
    let line = |w: &Window| w.thing(thing).line.clone();
    w.say(thing, "full 90\nsay One\nshorten\nwait").await;
    w.until("in its work", |w| line(w) == "Shortening its memory").await;
    w.until("it is through and says nothing yet", |w| line(w) == "Working").await;
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 1).await;
    w.say(thing, "full 90").await;
    w.ended(thing, 2).await;
    w.ok(Act::Shorten { thing }).await;
    w.until("the agent was told", |_| asked(&folder) == 1).await;
    assert_eq!(line(&w), "Shortening its memory");
    while w.busy(thing) {
        assert_eq!(line(&w), "Shortening its memory");
        w.wait(10).await;
    }
}

/// The first word is waited for once. After that it is at work, whatever it does not tell.
#[tokio::test]
async fn between_two_steps_it_does_not_wait_for_the_model() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "sleep 300\nran ls => a.txt\nwait").await;
    w.until("its first word is waited for", |w| w.thing(thing).line == "Waiting for the model").await;
    w.until("the command is over", |w| {
        w.all(thing).any(|it| matches!(&it.body, Body::Call(it) if it.state == CallState::Done))
    })
    .await;
    w.until("it is at work", |w| w.thing(thing).line == "Working").await;
}

/// Its program gives no words for what it thinks, and once its request got no answer. Both stood there as "Waiting for the model".
#[tokio::test]
async fn that_it_thinks_without_words_and_asks_again_is_said() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(thing, "sleep 100\nagain\nsleep 200\nthinks\nsleep 200\nsay Half\nagain\nsleep 200\nthinks\nwait").await;
    for line in [
        "Waiting for the model",
        "The model didn't respond. Trying again",
        "Thinking",
        "Writing",
        "The model didn't respond. Trying again",
        "Thinking",
    ] {
        w.until(line, |w| w.thing(thing).line == line).await;
    }
    assert!(!w.all(thing).any(|it| matches!(&it.body, Body::Words { done: false, .. })), "nobody writes any more");
}

/// Why it asks again, when it does so and which time that is: as its program says it, and for as long as it is so.
#[tokio::test]
async fn why_it_asks_again_is_said_and_when_it_does() {
    let (_folder, _host, mut w, thing) = desk().await;
    let all = "again 8000 2 10 Overloaded\nsleep 200\nthinks\nsleep 200\nagain 0 3 10 Overloaded\nsleep 200\n\
               run npm test\nagain 8000 4 10 Overloaded\nsleep 400\nran npm test\nagain 8000 5 10 Overloaded\nwait";
    w.say(thing, all).await;
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as Ms;
    for (line, waits) in [
        ("Overloaded. Trying again, 2 of 10", true),
        ("Thinking", false),
        ("Overloaded. Trying again, 3 of 10", false),
        ("Running npm test", false),
    ] {
        w.until(line, |w| w.thing(thing).line == line).await;
        let left = w.thing(thing).again.map(|at| at - now());
        assert_eq!(left.is_some(), waits, "{line}");
        assert!(left.is_none_or(|left| (1..=8_000).contains(&left)), "{left:?}");
    }
    // What runs says more.
    w.wait(200).await;
    assert_eq!((&*w.thing(thing).line, w.thing(thing).again), ("Running npm test", None));
    w.until("once more", |w| w.thing(thing).line == "Overloaded. Trying again, 5 of 10").await;
    assert!(w.thing(thing).again.is_some());
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, 1).await;
    assert_eq!(w.thing(thing).again, None, "it waits for nothing any more");
}

/// Claude thinks for a while and then sends all of it at once. How long it took counts from when it began. One that comes in
/// pieces, or without a sign before it, counts from its first word.
#[tokio::test]
async fn a_thought_took_as_long_as_it_was_thought() {
    let (_folder, _host, mut w, thing) = desk().await;
    w.say(
        thing,
        "sleep 50\nthinks\nsleep 700\nthink Late.\nread a.rs\nthink Bare.\nread b.rs\nponder One two three\nsay Done",
    )
    .await;
    w.ended(thing, 1).await;
    let thoughts: Vec<_> = w
        .all(thing)
        .filter_map(|it| {
            if let Body::Thought { text, took } = &it.body { Some((text.clone(), took.unwrap())) } else { None }
        })
        .collect();
    let [(late, long), (bare, short), (pieces, _)] = &thoughts[..] else { panic!("{thoughts:?}") };
    assert_eq!((&**late, &**bare, &**pieces), ("Late.", "Bare.", "One two three"));
    assert!((650..5_000).contains(long), "it thought for 700 ms and says {long}");
    assert!(*short < 650, "nobody knows that it thought before, and it says {short}");
}

#[tokio::test]
async fn words_that_are_said_meanwhile_come_after_it() {
    let (folder, _host, mut w, thing) = desk().await;
    w.say(thing, "full 50\nsay One").await;
    w.ended(thing, 1).await;
    w.ok(Act::Shorten { thing }).await;
    w.until("the agent does it", |_| asked(&folder) == 1).await;
    let (_, now) = say_now(thing, "say Two");
    w.ok(now).await;
    w.ended(thing, 2).await;
    assert_eq!(w.words(thing), ["One", "Two"]);
    assert_eq!((w.thing(thing).fill.unwrap().shortened, asked(&folder)), (1, 1));
    let log = told(folder.path());
    let at = |what: &str| log.iter().position(|line| line.starts_with(what)).unwrap();
    assert!(at("say shorten") < at("say say Two"), "{log:?}");
}

/// Only a few programs wait without work. The next one opens the same talk, and that is as full as before.
#[tokio::test]
async fn one_whose_program_has_ended_is_shortened_by_the_next() {
    let (_folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "full 50\nsay One").await;
    w.ended(thing, 1).await;
    for times in [1, 2] {
        host.kill_and_start();
        w.ok(Act::Shorten { thing }).await;
        w.until("it is shorter", |w| !w.busy(thing) && w.notes(thing).len() == times).await;
        assert_eq!((w.notes(thing), w.thing(thing).fill.unwrap().shortened), (vec![SHORTENED; times], times as u32));
    }
}

#[tokio::test]
async fn a_kill_in_the_middle_leaves_the_thread_as_it_was() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "full 50\nsay One").await;
    w.ended(thing, 1).await;
    // A computer with much to do gets to the stop only when the agent is through long ago.
    std::fs::write(folder.path().join("shortens-long"), "").unwrap();
    w.ok(Act::Shorten { thing }).await;
    w.until("the agent does it, and one sees it", |w| asked(&folder) == 1 && w.busy(thing)).await;
    host.kill_and_start();
    w.until("it rests", |w| !w.busy(thing)).await;
    let it = w.thing(thing);
    assert_eq!((&*it.line, &it.mark, it.fill.unwrap().shortened), ("One", &Mark::Seen, 0));
    assert_eq!((w.ends(thing).len(), w.notes(thing).len()), (1, 0));
    // A press once more is one that counts, and one can stop it.
    w.say(thing, "full 50\nsay Two").await;
    w.ended(thing, 2).await;
    w.ok(Act::Shorten { thing }).await;
    w.until("the agent does it again", |_| asked(&folder) == 2).await;
    w.ok(Act::Stop { thing }).await;
    w.until("it rests again", |w| !w.busy(thing) && !w.notes(thing).is_empty()).await;
    assert_eq!(w.notes(thing), ["Couldn't compact memory: you stopped it"]);
    assert_eq!(w.thing(thing).fill.unwrap().shortened, 0);
    w.say(thing, "say Three").await;
    w.ended(thing, 3).await;
    assert_eq!(w.words(thing), ["One", "Two", "Three"]);
}

/// Nova's own talk, with a program that has a moment only: that long nothing happens before it sees to its memory.
async fn nova() -> (tempfile::TempDir, Engine, Window, ThingId) {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::quick(folder.path());
    let mut w = Window::open(folder.path());
    w.until("Nova", |w| w.nova.is_some()).await;
    let nova = w.nova.unwrap();
    w.look_at(nova).await;
    (folder, host, w, nova)
}

/// Nobody waits for Nova because it tidies up by itself. But what is too long goes nowhere before there is room, and another
/// message does not change that.
#[tokio::test]
async fn in_novas_own_talk_another_message_does_not_end_what_the_first_one_needs() {
    let (folder, _host, mut w, nova) = nova().await;
    tell(&mut w, nova, "full 62\nsay One").await;
    w.ended(nova, 1).await;
    let long = folder.path().join("shortens-long");
    std::fs::write(&long, "").unwrap();
    tell(&mut w, nova, "refuse shorter prompt is too long\nsay Two").await;
    w.until("it makes room", |_| asked(&folder) == 1).await;
    let (_, mut act) = desk::say(nova, "say Three");
    if let Act::Say { pick: to, .. } = &mut act {
        *to = Some(pick("fine"));
    }
    w.ok(act).await;
    w.wait(300).await;
    std::fs::remove_file(&long).unwrap();
    w.until("both answers", |w| w.words(nova).len() == 3 && !w.busy(nova)).await;
    assert_eq!((w.words(nova), asked(&folder)), (vec!["One", "Two", "Three"], 1));
    let starts = told(folder.path()).iter().filter(|it| it.starts_with("start ")).count();
    assert_eq!(starts, 1, "it has its memory");
}

async fn tell(w: &mut Window, thing: ThingId, text: &str) {
    let (item, pick) = (ItemId::new(), Some(pick("fine")));
    w.ok(Act::Say {
        thing,
        item,
        text: text.into(),
        files: vec![],
        pick,
        how: How::Now,
        chosen: vec![],
        by_hand: vec![],
    })
    .await;
}

#[tokio::test]
async fn nova_shortens_its_own_talk_when_nobody_waits_and_nobody_sees_it() {
    let (folder, _host, mut w, nova) = nova().await;
    tell(&mut w, nova, "full 20\nsay Too little to be worth it").await;
    w.ended(nova, 1).await;
    w.wait(900).await;
    assert_eq!(asked(&folder), 0);
    tell(&mut w, nova, "full 62\nsay It is all there").await;
    w.ended(nova, 2).await;
    let rests = w.thing(nova).mark;
    w.until("it is shorter", |w| {
        assert_eq!(w.thing(nova).mark, rests, "and it never looks busy");
        used(w, nova) == Some(12_400)
    })
    .await;
    w.wait(900).await;
    assert_eq!((w.notes(nova), asked(&folder)), (Vec::<&str>::new(), 1));
    assert_eq!(w.ends(nova).len(), 2);
}

#[tokio::test]
async fn who_says_something_does_not_wait_until_nova_has_shortened_its_talk() {
    let (folder, _host, mut w, nova) = nova().await;
    tell(&mut w, nova, "full 62\nsay One").await;
    w.ended(nova, 1).await;
    let end = std::time::Instant::now() + LONG_ENOUGH;
    while asked(&folder) == 0 {
        assert!(std::time::Instant::now() < end, "it never began");
        w.wait(5).await;
    }
    tell(&mut w, nova, "say Two").await;
    w.ended(nova, 2).await;
    assert_eq!((w.words(nova), used(&w, nova)), (vec!["One", "Two"], Some(124_000)), "it was broken off");
    // And it is made up for, once.
    w.until("it is shorter", |w| used(w, nova) == Some(12_400)).await;
    assert_eq!(asked(&folder), 2);
}
