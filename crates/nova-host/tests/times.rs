//! When a thread worked and when it waited, as the windows hear it.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;

#[tokio::test]
async fn work_and_waiting_for_the_person_are_told_apart() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.look_at(thing).await;
    w.say(thing, "say Begun\nsleep 50\nchoose Red, Green\nsleep 50\nsay After it").await;
    w.until("it asks", |w| w.thing(thing).mark == Mark::Asks).await;
    let kinds = |w: &Window| w.thing(thing).times.last.iter().map(|s| (s.waits, s.until.is_some())).collect::<Vec<_>>();
    assert_eq!(kinds(&w), [(false, true), (true, false)]);
    let ask = w.asks(thing)[0].id;
    // An answer in the same millisecond is no wait.
    w.wait(20).await;
    w.ok(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    w.ended(thing, 1).await;
    w.until("it rests", |w| !w.busy(thing)).await;
    assert_eq!(kinds(&w), [(false, true), (true, true), (false, true)]);
    let times = &w.thing(thing).times;
    let worked: Ms = times.last.iter().filter(|s| !s.waits).map(|s| s.until.unwrap() - s.from).sum();
    assert_eq!(times.hours.iter().map(|it| it.1).sum::<Ms>(), worked);
}

#[tokio::test]
async fn a_thread_says_when_something_last_came_and_how_full_its_agent_is() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.look_at(thing).await;
    w.say(thing, "say Begun\nsleep 700\nsay Still here\nsleep 700\nsay Done").await;
    w.until("it works", |w| w.busy(thing) && w.words(thing) == ["Begun"]).await;
    let first = w.thing(thing).times.heard;
    assert!(first > 0);
    // Ten minutes later it says something, in the middle of its turn.
    std::fs::write(folder.path().join("clock"), "600000").unwrap();
    w.until("it was heard", |w| w.thing(thing).times.heard > first + 590_000 && w.busy(thing)).await;
    assert!(w.thing(thing).touched < first + 60_000, "that is only when it began");
    w.ended(thing, 1).await;
    w.until("how full", |w| w.thing(thing).fill.is_some_and(|it| (it.used, it.all) == (1280, 200_000))).await;
}

#[tokio::test]
async fn the_hours_in_which_the_computer_was_off_are_no_work() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.look_at(thing).await;
    w.say(thing, "say Begun\nwait").await;
    w.until("it works", |w| w.busy(thing) && w.words(thing) == ["Begun"]).await;
    host.kill();
    std::fs::write(folder.path().join("clock"), (3 * times::HOUR).to_string()).unwrap();
    host.start_again();
    w.until("it was cut off", |w| !w.busy(thing)).await;
    let all = &w.thing(thing).times;
    let sum: Ms = all.hours.iter().map(|it| it.1).sum();
    assert!(sum < 60_000, "{all:?}");
    assert!(all.last.iter().all(|s| s.until.is_some()), "{all:?}");
}
