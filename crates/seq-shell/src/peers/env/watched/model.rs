//! One watch on another computer, walked through every order of its events up to a bound: its link goes and comes
//! (a new session may come without the old one going), the other computer answers, refuses, times out, pushes, serves
//! a watch it no longer has or restarts (heard as no link event here), this computer's network starts again, time
//! passes to the next timer, a thread is opened or closed here and discarded there. [`step`] is the real one; the endpoint, the other computer and what
//! the callers do with the effects are a hand model of env.rs (`Viewing::start`, `back`, `down`, `unheard`,
//! `view_started`, `note`) and seq-peer env.rs (an ack or push for a watch not served is answered by its end).
//! Every event is followed by a pass, as the channel's loop makes one after it: `Probe`, then `Tick`.
use super::*;
use crate::explore::explore;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Shell,
    Thread,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct World {
    kind: Kind,
    /// Times are from now: a pass is at 0.
    w: Watched,
    /// Its watch waits for its answer (its id in `Viewing::starting`).
    asking: bool,
    link: bool,
    /// The watches the other computer serves this one (its feeds), by id.
    there: BTreeSet<u64>,
    /// Said again as the link came back (its cursors), or asked whether it is still served, not answered yet.
    resent: Option<u64>,
    /// A stop that has not gone yet: it goes when the link comes back.
    stop: Option<u64>,
    /// A shell: a thread from another computer is open here. A thread: its window is open (closed, it is gone here).
    open: bool,
    /// The thread was discarded there.
    gone: bool,
    /// The watch whose numbering the view's counters are in (the one whose answer started it).
    view: Option<u64>,
    /// Refusals and time outs since the last answer, link back or network start (at most 4).
    fails: u8,
    next: u64,
}

#[derive(Clone, Copy, Debug)]
enum Ev {
    /// The link comes up, or a new session comes while it is up.
    Up,
    Down,
    /// The other computer answers the watch asked (refuses it when its thread is gone).
    Answer,
    /// The watch asked has no answer in time.
    TimeOut,
    /// Each feed there pushes an item.
    Push,
    /// The answer to what was said again: a sign of life, or the end of a watch not served.
    Reply,
    /// The other computer restarts: its feeds and counters go.
    Restart,
    /// This computer's network starts again.
    Again,
    /// Time passes to the next timer.
    Wait,
    /// A shell: something is opened or the last thing closed here. A thread: its window closes.
    Open,
    /// The thread is discarded there.
    Discard,
}

/// Which transition a control breaks on purpose.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Break {
    None,
    /// The link coming back is not passed to the watch (sentence 1).
    NoBack,
    /// An end leaves a shell's status trusted (sentence 2).
    KeepUp,
    /// The other computer keeps feeding a thread discarded there (sentence 3).
    FeedGone,
    /// A refusal is asked again after a fixed 15 s (sentence 4).
    Fixed,
    /// A shell's answer does not replace its view (sentence 5).
    KeepCounter,
    /// A watch heard nothing from never asks whether it is still served (sentence 1).
    NoKeep,
}

/// When the channel wakes for this watch next: its probe, or its retry (env.rs's waits).
fn wake(w: &World) -> Option<i64> {
    if w.kind == Kind::Thread && !w.open {
        return None;
    }
    let retry = w.w.retry(w.open);
    [w.w.probe, w.w.ping, w.w.keep]
        .into_iter()
        .flatten()
        .chain(retry)
        .min()
}

fn send_stop(w: &mut World, id: u64) {
    match w.link {
        true => {
            w.there.remove(&id);
        }
        false => w.stop = Some(id),
    }
}

/// The effects of one step, as the callers do them.
fn effects(w: &mut World, fx: Vec<Effect>) {
    for e in fx {
        match e {
            Effect::Ask => {
                let id = w.next;
                w.next += 1;
                w.w = step(&w.w, Event::Asked { id }).0;
                w.asking = true;
            }
            Effect::Unwatch(id) => {
                w.asking = false;
                send_stop(w, id);
            }
            Effect::Resend(id) => w.resent = Some(id),
            // A shell's answer is read as an item (`pushed`); the code takes its `{}` as `Heard` while trusted, the same
            // here, as only a trusted shell asks.
            Effect::Ping(id) => w.resent = Some(id),
            // A thread's live view ends on screen (`drop_live`); a shell's status is read again.
            Effect::Lost if w.kind == Kind::Thread => w.view = None,
            Effect::Lost => {}
        }
    }
}

fn go(w: &mut World, e: Event, b: Break) {
    let before = w.w;
    let (n, fx) = step(&w.w, e);
    w.w = n;
    if b == Break::KeepUp && matches!(e, Event::Ended { .. }) {
        w.w.up = before.up;
    }
    if b == Break::NoKeep {
        w.w.keep = None;
    }
    effects(w, fx);
}

/// The channel's pass: watches with no sign of life are let go, then those with none are asked.
fn pass(w: &mut World, b: Break) {
    if w.kind == Kind::Thread && !w.open {
        return;
    }
    go(w, Event::Probe { at: 0 }, b);
    go(
        w,
        Event::Tick {
            at: 0,
            open: w.open,
        },
        b,
    );
}

fn refused(w: &mut World, b: Break) -> Result<(), String> {
    w.asking = false;
    w.fails = (w.fails + 1).min(4);
    let gone = w.kind == Kind::Thread && w.gone;
    go(w, Event::Refused { at: 0, gone }, b);
    if b == Break::Fixed {
        w.w.retry_at = RETRY_MS;
    }
    let least = (RETRY_MS << (w.fails - 1)).min(RETRY_MAX_MS);
    match wake(w) {
        Some(d) if d < least || d > RETRY_MAX_MS => Err(format!(
            "sentence 4: refused {} times in a row, asked again in {d} ms",
            w.fails
        )),
        _ => Ok(()),
    }
}

/// Item `id` reaches this computer.
fn pushed(w: &mut World, id: u64, b: Break) -> Result<(), String> {
    if w.w.watch != Some(id) || (w.kind == Kind::Thread && !w.open) {
        // seq-peer: a push for a watch not held is answered by a stop.
        w.there.remove(&id);
        return Ok(());
    }
    if w.asking {
        return Ok(());
    }
    if w.view != Some(id) {
        return Err(format!(
            "sentence 5: an item of watch {id} read against the counters of {:?}",
            w.view
        ));
    }
    let e = match w.kind {
        Kind::Shell => Event::Read { at: 0 },
        Kind::Thread => Event::Heard { at: 0 },
    };
    go(w, e, b);
    Ok(())
}

fn ended(w: &mut World, id: u64, b: Break) {
    if w.w.watch == Some(id) && (w.kind == Kind::Shell || w.open) {
        go(w, Event::Ended { at: 0 }, b);
        if w.kind == Kind::Thread {
            w.view = None;
        }
    }
}

/// Times from now again, and the ids renamed in order of first use, so that states differing only by them are one.
fn normal(mut w: World) -> World {
    w.w.retry_at = w.w.retry_at.max(0);
    w.w.probe = w.w.probe.map(|p| p.max(0));
    w.w.ping = w.w.ping.map(|p| p.max(0));
    w.w.keep = w.w.keep.map(|p| p.max(0));
    // A watch held or gone never reads its retry before writing it again.
    if w.w.watch.is_some() || w.w.gone {
        w.w.retry_at = 0;
    }
    // Past 5 tries every wait is the ceiling.
    w.w.tries = w.w.tries.min(5);
    // Feeds there of watches this computer no longer holds behave alike (a push stops each): one stands for them all.
    let named: Vec<u64> = (w.w.watch.into_iter())
        .chain(w.view)
        .chain(w.resent)
        .chain(w.stop)
        .collect();
    let stale: Vec<u64> = w
        .there
        .iter()
        .copied()
        .filter(|id| !named.contains(id))
        .collect();
    for id in stale.iter().skip(1) {
        w.there.remove(id);
    }
    let mut ids: Vec<u64> = vec![];
    let seen = (w.w.watch.into_iter())
        .chain(w.there.iter().copied())
        .chain(w.view)
        .chain(w.resent)
        .chain(w.stop);
    for id in seen {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let to = |id: u64| ids.iter().position(|x| *x == id).unwrap() as u64 + 1;
    w.w.watch = w.w.watch.map(to);
    w.there = w.there.iter().map(|id| to(*id)).collect();
    w.view = w.view.map(to);
    w.resent = w.resent.map(to);
    w.stop = w.stop.map(to);
    w.next = ids.len() as u64 + 1;
    w
}

fn events(w: &World) -> Vec<Ev> {
    let mut v = vec![
        Ev::Up,
        Ev::Down,
        Ev::Answer,
        Ev::TimeOut,
        Ev::Push,
        Ev::Reply,
    ];
    v.extend([Ev::Restart, Ev::Again, Ev::Wait]);
    match w.kind {
        Kind::Shell => v.push(Ev::Open),
        Kind::Thread if w.open => v.extend([Ev::Open, Ev::Discard]),
        Kind::Thread => {}
    }
    v
}

/// One event, then the pass, without the sentences.
fn apply(w: &World, e: &Ev, b: Break) -> Result<Option<World>, String> {
    let mut w = w.clone();
    let thread = w.kind == Kind::Thread;
    match *e {
        Ev::Up => {
            w.link = true;
            if let Some(id) = w.stop.take() {
                w.there.remove(&id);
            }
            if b != Break::NoBack && (!thread || w.open) {
                w.fails = 0;
                let waiting = w.asking;
                go(&mut w, Event::Back { at: 0, waiting }, b);
            }
        }
        Ev::Down if w.link => {
            w.link = false;
            w.resent = None;
            if !thread || w.open {
                go(&mut w, Event::Down, b);
            }
        }
        Ev::Answer if w.asking && w.link => {
            let id = w.w.watch.expect("an ask has its watch");
            if thread && w.gone {
                refused(&mut w, b)?;
            } else {
                w.asking = false;
                w.fails = 0;
                w.there.insert(id);
                go(&mut w, Event::Answered { at: 0 }, b);
                // A shell's answer replaces its view; a thread's view runs on (its counters go with `drop_live`).
                match w.kind {
                    Kind::Shell if b != Break::KeepCounter || w.view.is_none() => w.view = Some(id),
                    Kind::Shell => {}
                    Kind::Thread => w.view = w.view.or(Some(id)),
                }
            }
        }
        Ev::TimeOut if w.asking => refused(&mut w, b)?,
        Ev::Push if w.link && !w.there.is_empty() => {
            for id in w.there.clone() {
                pushed(&mut w, id, b)?;
            }
        }
        Ev::Reply if w.link && w.resent.is_some() => {
            let id = w.resent.take().unwrap();
            match w.there.contains(&id) {
                true => pushed(&mut w, id, b)?,
                false => ended(&mut w, id, b),
            }
        }
        Ev::Restart => w.there.clear(),
        Ev::Again => {
            w.asking = false;
            w.fails = 0;
            w.resent = None;
            w.stop = None;
            w.link = false;
            if !thread || w.open {
                go(&mut w, Event::Restart, b);
            }
            if thread {
                w.view = None;
            }
        }
        Ev::Wait => match wake(&w) {
            Some(d) if d > 0 => {
                w.w.retry_at -= d;
                w.w.probe = w.w.probe.map(|p| p - d);
                w.w.ping = w.w.ping.map(|p| p - d);
                w.w.keep = w.w.keep.map(|p| p - d);
            }
            _ => return Ok(None),
        },
        Ev::Open if thread && w.open => {
            go(&mut w, Event::Close, b);
            w.open = false;
            w.view = None;
        }
        Ev::Open if !thread => w.open ^= true,
        Ev::Discard if !w.gone => {
            w.gone = true;
            // The computer that discarded it ends its feeds of it, telling the watcher when the link is up.
            if b != Break::FeedGone {
                for id in std::mem::take(&mut w.there) {
                    if w.link {
                        ended(&mut w, id, b);
                    }
                }
            }
        }
        _ => return Ok(None),
    }
    pass(&mut w, b);
    Ok(Some(normal(w)))
}

/// The watch left alone with its link up and no link event: answers come, what was said again or asked is answered,
/// time passes, till the watch held is fed.
fn settle(w: &World, b: Break) -> Result<World, String> {
    let mut w = w.clone();
    for _ in 0..12 {
        let fed = w.w.watch.is_some_and(|id| w.there.contains(&id)) && w.w.probe.is_none();
        let e = if w.asking {
            Ev::Answer
        } else if w.resent.is_some() {
            Ev::Reply
        } else if fed {
            break;
        } else if wake(&w).is_some_and(|d| d > 0) {
            Ev::Wait
        } else {
            break;
        };
        match apply(&w, &e, b)? {
            Some(n) => w = n,
            None => break,
        }
    }
    Ok(w)
}

fn sentences(w: &World, b: Break) -> Result<(), String> {
    let current = w.w.watch.is_some() && !w.asking && w.w.probe.is_none();
    if w.kind == Kind::Shell && w.w.up && !current {
        return Err(format!(
            "sentence 2: the shell's status is trusted with watch {:?} asking={} probe={:?}",
            w.w.watch, w.asking, w.w.probe
        ));
    }
    if w.kind == Kind::Shell && !w.open && w.fails > 0 && w.w.watch.is_none() && wake(w).is_some() {
        return Err(
            "sentence 4: nothing is open and a refused shell watch is still retried".into(),
        );
    }
    if !w.link {
        return Ok(());
    }
    let s = settle(w, b)?;
    let wanted = w.open && !(w.kind == Kind::Thread && w.gone);
    if wanted {
        let id = s.w.watch;
        let live = id.is_some_and(|id| s.there.contains(&id)) && !s.asking && s.w.probe.is_none();
        if !live || (s.kind == Kind::Shell && !s.w.up) {
            return Err(format!(
                "sentence 1: with the link up and quiet the watch is not live again: watch {:?} there {:?} up={}",
                s.w.watch, s.there, s.w.up
            ));
        }
    }
    if w.kind == Kind::Thread && (!w.open || w.gone) {
        let held = s.w.watch.is_some() || s.asking || s.stop.is_some();
        if held || wake(&s).is_some() {
            return Err(format!(
                "sentence 3: closed or discarded, it still holds watch {:?} (asking={}, stop {:?}, timer {:?})",
                s.w.watch,
                s.asking,
                s.stop,
                wake(&s)
            ));
        }
    }
    Ok(())
}

fn next(w: &World, e: &Ev, b: Break) -> Result<World, String> {
    match apply(w, e, b)? {
        Some(n) => {
            sentences(&n, b)?;
            Ok(n)
        }
        None => Ok(w.clone()),
    }
}

const DEPTH: usize = 24;

fn start(kind: Kind) -> World {
    let mut w = World {
        kind,
        w: Watched {
            thread: kind == Kind::Thread,
            ..Watched::default()
        },
        asking: false,
        link: true,
        there: BTreeSet::new(),
        resent: None,
        stop: None,
        open: true,
        gone: false,
        view: None,
        fails: 0,
        next: 1,
    };
    pass(&mut w, Break::None);
    normal(w)
}

fn walk(kind: Kind, b: Break) -> Result<usize, String> {
    explore(start(kind), DEPTH, events, |w, e| next(w, e, b))
}

#[test]
fn every_order_of_a_watchs_events_to_the_depth_keeps_the_five_sentences() {
    for kind in [Kind::Shell, Kind::Thread] {
        match walk(kind, Break::None) {
            Ok(n) => println!("{kind:?}: {n} states to depth {DEPTH}"),
            Err(e) => panic!("{kind:?}: {e}"),
        }
    }
}

const BREAKS: [(Break, Kind, &str); 6] = [
    (Break::NoBack, Kind::Thread, "sentence 1"),
    (Break::KeepUp, Kind::Shell, "sentence 2"),
    (Break::FeedGone, Kind::Thread, "sentence 3"),
    (Break::Fixed, Kind::Thread, "sentence 4"),
    (Break::KeepCounter, Kind::Shell, "sentence 5"),
    (Break::NoKeep, Kind::Thread, "sentence 1"),
];

#[test]
fn each_sentence_breaks_in_the_walk_when_one_transition_does() {
    for (b, kind, sentence) in BREAKS {
        match walk(kind, b) {
            Err(e) if e.starts_with(sentence) => println!("{b:?}: {e}"),
            other => panic!("{b:?} should break {sentence}: {other:?}"),
        }
    }
}
