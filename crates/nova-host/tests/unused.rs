//! What nobody used for as long as the person chose is put away by its engine, and nothing else is.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_host::Limits;
use nova_model::*;
use std::{path::Path, sync::atomic::Ordering::Relaxed, time::Duration};
use uuid::Uuid;

const MINUTE: Ms = 60_000;
const HOUR: Ms = 60 * MINUTE;

fn host(folder: &Path) -> Here {
    Here::with(folder, &[], Limits { tick: Duration::from_millis(5), ..Limits::default() })
}

fn later(ms: Ms) {
    nova_store::AHEAD.fetch_add(ms, Relaxed);
}

fn uses(w: &Window, things: Vec<(ThingId, Ms)>) {
    w.send(Up::Uses(Uses { window: Uuid::nil(), things, only_here: vec![] }));
}

/// Somebody sits there for so long and has this one in hand.
async fn there(w: &mut Window, thing: ThingId, minutes: usize) {
    for _ in 0..minutes {
        later(MINUTE);
        uses(w, vec![(thing, 0)]);
        w.wait(60).await;
    }
}

/// Until this one is put away. A busy computer may see several of these minutes as one leap of its clock.
async fn goes(w: &mut Window, used: ThingId, old: ThingId) {
    for _ in 0..200 {
        there(w, used, 1).await;
        if w.thing(old).settled {
            return;
        }
    }
    panic!("it never went");
}

async fn session(w: &mut Window) -> ThingId {
    w.make(Kind::Thread { pick: None }).await
}

#[tokio::test]
async fn in_the_morning_what_was_used_stands_there_and_the_rest_goes_once_somebody_is_there() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old, seen) = (session(&mut w).await, session(&mut w).await, session(&mut w).await);
    w.look_at(seen).await;
    there(&mut w, used, 12).await;
    // The computer sleeps. In its first moments nothing moves.
    later(13 * HOUR);
    there(&mut w, used, 8).await;
    assert!([used, old, seen].iter().all(|it| !w.thing(*it).settled));
    goes(&mut w, used, old).await;
    assert!(!w.thing(used).settled && !w.thing(seen).settled);
    // One press brings it back, and then it is new again.
    w.ok(Act::Settle { id: old, settled: false, at: None }).await;
    uses(&w, vec![(old, 0)]);
    there(&mut w, used, 5).await;
    assert!(!w.thing(old).settled);
}

#[tokio::test]
async fn with_never_nothing_goes_and_another_time_counts_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old) = (session(&mut w).await, session(&mut w).await);
    w.until("its name", |w| w.nova.is_some()).await;
    let nova = w.nova.unwrap();
    w.ok(Act::Tidy { id: nova, tidy: Tidy { hours: 0, at: 1 } }).await;
    there(&mut w, used, 12).await;
    later(400 * HOUR);
    there(&mut w, used, 14).await;
    assert!(!w.thing(old).settled);
    w.ok(Act::Tidy { id: nova, tidy: Tidy { hours: 168, at: 2 } }).await;
    goes(&mut w, used, old).await;
}

/// Nobody knows what is used in it.
#[tokio::test]
async fn nothing_goes_while_a_window_is_there_that_does_not_tell_what_is_used() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old) = (session(&mut w).await, session(&mut w).await);
    there(&mut w, used, 12).await;
    let mut phone = Window::open(folder.path());
    phone.until("the list", |w| w.things.contains_key(&old)).await;
    for _ in 0..13 {
        later(HOUR);
        there(&mut w, used, 1).await;
    }
    there(&mut w, used, 14).await;
    assert!(!w.thing(old).settled);
    // It is gone, and was there until now.
    phone.close().await;
    there(&mut w, used, 14).await;
    assert!(!w.thing(old).settled, "it could have been read there");
    later(12 * HOUR);
    goes(&mut w, used, old).await;
}

#[tokio::test]
async fn words_that_were_typed_on_a_phone_without_a_line_bring_it_back_for_both() {
    let folder = tempfile::tempdir().unwrap();
    let _host = host(folder.path());
    let mut w = Window::open(folder.path());
    uses(&w, vec![]);
    let (used, old) = (session(&mut w).await, session(&mut w).await);
    there(&mut w, used, 2).await;
    later(13 * HOUR);
    goes(&mut w, used, old).await;
    later(HOUR);
    let mut phone = Window::open(folder.path());
    phone.until("the list", |w| w.things.contains_key(&old)).await;
    assert!(phone.thing(old).settled);
    uses(&phone, vec![(old, 3 * HOUR)]);
    w.until("it is back", |w| !w.thing(old).settled).await;
    phone.until("it is back there too", |w| !w.thing(old).settled).await;
}
