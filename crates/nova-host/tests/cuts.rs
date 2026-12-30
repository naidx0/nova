//! A line that breaks again and again. What has wholly come is kept, and never comes a second time.
#![allow(clippy::unwrap_used)]

use crate::desk::{Engine, Window};

use nova_link::{Later, Local, Road, Stream};
use nova_model::*;
use nova_store::{Keep, Store};
use std::{
    io,
    path::Path,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Each line ends after so many bytes to the window. All of them are counted.
struct Breaks {
    road: Local,
    every: usize,
    came: Arc<AtomicUsize>,
}

struct Cut {
    line: Box<dyn Stream>,
    left: usize,
    came: Arc<AtomicUsize>,
}

impl Road for Breaks {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let line = self.road.dial().await?;
            Ok(Box::new(Cut { line, left: self.every, came: self.came.clone() }) as Box<dyn Stream>)
        })
    }
}

impl AsyncRead for Cut {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, to: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        if self.left == 0 {
            return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
        }
        let mut some = [0; 16 << 10];
        let most = some.len().min(self.left).min(to.remaining());
        let mut some = ReadBuf::new(&mut some[..most]);
        let read = Pin::new(&mut self.line).poll_read(cx, &mut some);
        to.put_slice(some.filled());
        self.left -= some.filled().len();
        self.came.fetch_add(some.filled().len(), Relaxed);
        read
    }
}

impl AsyncWrite for Cut {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, from: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.line).poll_write(cx, from)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.line).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.line).poll_shutdown(cx)
    }
}

fn over(folder: &Path, every: usize) -> (Window, Arc<AtomicUsize>) {
    let came = Arc::<AtomicUsize>::default();
    (Window::by(Breaks { road: Local::of(folder).unwrap(), every, came: came.clone() }), came)
}

/// So many sessions, each written by itself as in life, and in the first one so many answers of this length.
fn fill(folder: &Path, sessions: usize, items: usize, long: usize) -> ThingId {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let workspace = WorkspaceId::new();
    store.write(Keep::Soon, |w| w.put_workspace(Workspace::new(workspace, "Work".into(), None, 1))).unwrap();
    let all: Vec<_> = (0..sessions).map(|_| ThingId::new()).collect();
    for (n, id) in all.iter().enumerate() {
        let kind = Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
        store.write(Keep::Soon, |w| w.put_thing(Thing::new(*id, workspace, kind, format!("Session {n}"), 1))).unwrap();
    }
    for n in 0..items {
        let text = format!("{n} {}", "word ".repeat(long / 5));
        store.write(Keep::Soon, |w| w.add(all[0], ItemId::new(), None, Body::Words { text, done: true })).unwrap();
    }
    all[0]
}

#[tokio::test]
async fn a_long_talk_comes_over_a_line_that_always_breaks_and_costs_little_more() {
    let folder = tempfile::tempdir().unwrap();
    let thing = fill(folder.path(), 1, 100, 170_000);
    let _engine = Engine::start(folder.path());
    let whole = |w: &Window| w.items.get(&thing).is_some_and(|it| it.len() == 100);
    let mut costs = vec![];
    for every in [usize::MAX, 5_000_000, 1_000_000] {
        let (mut w, came) = over(folder.path(), every);
        w.send(Up::Open { thing, since: None, last: 100 });
        w.until("the whole talk", whole).await;
        costs.push(came.load(Relaxed));
        println!("cut every {every}: {} bytes came, {} cuts", costs[costs.len() - 1], w.byes);
        assert!(every == usize::MAX || w.byes >= 17_000_000 / every);
    }
    assert!(costs[0] > 17_000_000);
    assert!(costs.iter().all(|it| it * 10 <= costs[0] * 12), "more than 1.2 times what it takes: {costs:?}");
}

#[tokio::test]
async fn what_changes_there_while_half_of_it_is_here_comes_too() {
    let folder = tempfile::tempdir().unwrap();
    let thing = fill(folder.path(), 1, 100, 30_000);
    let _engine = Engine::start(folder.path());
    let mut there = Window::open(folder.path());
    there.look_at(thing).await;
    // Its words go on while the other one still gets what was said before, and it ends in between.
    there.say(thing, "say first").await;
    there.ended(thing, 1).await;
    there.say(thing, "type 600").await;
    let (mut w, _) = over(folder.path(), 400_000);
    w.send(Up::Open { thing, since: None, last: 100 });
    w.until("a part of it", |w| w.byes > 2).await;
    there.ended(thing, 2).await;
    there.say(thing, "say last").await;
    there.ended(thing, 3).await;
    let newest = |w: &Window| w.items[&thing].values().next_back().cloned();
    let last = newest(&there);
    w.until("the last of it", |w| newest(w) == last).await;
    let first = w.items[&thing].keys().next().unwrap();
    let same: Vec<_> = there.items[&thing].range(first..).collect();
    assert!(
        same.len() >= 100 && w.items[&thing].iter().collect::<Vec<_>>() == same,
        "the two windows show different talks"
    );
}

#[tokio::test]
async fn a_long_list_comes_over_a_line_that_always_breaks() {
    let folder = tempfile::tempdir().unwrap();
    fill(folder.path(), 3_000, 0, 0);
    let _engine = Engine::start(folder.path());
    let mut costs = vec![];
    for every in [usize::MAX, 300_000] {
        let (mut w, came) = over(folder.path(), every);
        w.until("every session", |w| w.things.len() == 3_001).await;
        costs.push(came.load(Relaxed));
        println!("cut every {every}: {} bytes came, {} cuts", costs[costs.len() - 1], w.byes);
    }
    assert!(costs[0] > 800_000 && costs[1] * 10 <= costs[0] * 13, "{costs:?}");
}

/// So many more came in this session while its window was away, and one that the window has is another one now.
fn goes_on(folder: &Path, thing: ThingId, more: usize) {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let old = store.older(thing, 51, 1).unwrap().remove(0);
    let add = |w: &mut nova_store::Write| {
        w.put_item(Item { body: Body::Words { text: format!("Another one of {more}"), done: true }, ..old })?;
        for n in 0..more {
            let text = format!("more {n} {}", "word ".repeat(100));
            w.add(thing, ItemId::new(), None, Body::Words { text, done: true })?;
        }
        Ok(())
    };
    store.write(Keep::Disk, add).unwrap();
}

/// An agent works for hours while the phone sleeps. What is in sight then is the end of it, and that was all of it before.
#[tokio::test]
async fn who_comes_back_after_hours_hears_the_last_page_and_not_all_that_was_missed() {
    let folder = tempfile::tempdir().unwrap();
    let thing = fill(folder.path(), 1, 100, 500);
    let mut engine = Engine::start(folder.path());
    let (mut w, came) = over(folder.path(), usize::MAX);
    w.send(Up::Open { thing, since: None, last: 100 });
    let last = |w: &Window, n: u64| w.items.get(&thing).is_some_and(|it| it.contains_key(&n));
    w.until("the talk", |w| last(w, 100)).await;
    let mut end = 100;
    for (more, most) in [(20, 40_000), (5_000, 200_000)] {
        engine.kill();
        goes_on(folder.path(), thing, more);
        let before = came.load(Relaxed);
        engine.start_again();
        end += more as u64;
        w.until("the last of it", |w| last(w, end)).await;
        let cost = came.load(Relaxed) - before;
        println!("{more} missed: {cost} bytes");
        assert!(cost < most, "{cost} bytes for {more} that were missed");
        let all = &w.items[&thing];
        assert!(
            matches!(&all[&50].body, Body::Words { text, .. } if *text == format!("Another one of {more}")),
            "an old one as if new"
        );
        assert!((end - 99.min(more as u64 - 1)..=end).all(|n| all.contains_key(&n)), "a hole at the end");
    }
}
