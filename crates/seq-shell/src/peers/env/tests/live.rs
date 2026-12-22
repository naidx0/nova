//! Computers in one process on the in-memory network, each with its own stores: a thread running on one (its real run
//! pump) streams to the window of another that holds it open ([`EnvHandle::watch_thread`]), from the start or from
//! mid-turn, through a dropped link, a removal from the circle and a closed window.
use super::*;
use crate::live::Live;
use sequence_core::approval::{ApprovalHub, Mode};
use std::time::Instant;
use tokio::sync::mpsc;

/// What one computer's window heard, each event with when it came.
#[derive(Default)]
struct Window(Mutex<Vec<(Instant, String, Value)>>);

impl crate::Events for Window {
    fn emit(&self, topic: &str, payload: Value) {
        (self.0.lock().unwrap()).push((Instant::now(), topic.into(), payload));
    }
}

impl Window {
    /// The events of thread `copy`, in order, with when each came.
    fn of(&self, copy: i64) -> Vec<(Instant, AgentEvent)> {
        (self.0.lock().unwrap().iter())
            .filter(|(_, topic, p)| topic == "thread://event" && p["thread_id"] == copy)
            .filter_map(|(at, _, p)| Some((*at, serde_json::from_value(p["event"].clone()).ok()?)))
            .collect()
    }

    /// What the window shows live of `copy`: the events since it last read the thread from the store (an end), a run's
    /// own end left out, each run of text pieces as one.
    fn shown(&self, copy: i64) -> Vec<Value> {
        let mut evs: Vec<AgentEvent> = self.of(copy).into_iter().map(|(_, e)| e).collect();
        while matches!(evs.last(), Some(AgentEvent::Done { .. })) {
            evs.pop();
        }
        let from = (evs.iter())
            .rposition(|e| matches!(e, AgentEvent::Done { .. }))
            .map_or(0, |i| i + 1);
        let mut out: Vec<Value> = vec![];
        for e in &evs[from..] {
            match (e, out.last_mut()) {
                (AgentEvent::Text { delta, .. }, Some(last)) if last["type"] == "text" => {
                    let joined = format!("{}{delta}", last["delta"].as_str().unwrap_or_default());
                    last["delta"] = json!(joined);
                }
                _ => out.push(serde_json::to_value(e).unwrap()),
            }
        }
        out
    }

    /// The words the window shows live of `copy`.
    fn text(&self, copy: i64) -> String {
        (self.shown(copy).iter())
            .filter_map(|e| e["delta"].as_str().map(String::from))
            .collect()
    }

    /// Whether the last thing the window heard of `copy` is an end (it reads the thread as stored).
    fn ended(&self, copy: i64) -> bool {
        matches!(self.of(copy).last(), Some((_, AgentEvent::Done { .. })))
    }

    fn told(&self, topic: &str) -> usize {
        (self.0.lock().unwrap().iter())
            .filter(|(_, t, _)| t == topic)
            .count()
    }
}

/// A window on `env`: what it hears.
fn window_of(env: &EnvHandle) -> Arc<Window> {
    let w = Arc::new(Window::default());
    env.attach(Side {
        taps: Arc::default(),
        events: w.clone(),
        waiting: Box::new(Vec::new),
    });
    w
}

/// The run engine of the computer that runs thread `t`, attached to its channel, and `t` running (an engine that starts
/// settles a thread left running with no run as failed).
fn engine(p: &Pc, env: &EnvHandle, t: i64) -> Arc<Live> {
    let live = runs_on(p, t);
    env.attach(Side::of(&live));
    live
}

/// The run engine of the computer that runs thread `t`, and `t` running.
fn runs_on(p: &Pc, t: i64) -> Arc<Live> {
    let dir = p._dir.path().to_path_buf();
    let live = Live::new_in(
        p.store.clone(),
        ApprovalHub::new(Mode::Auto).0,
        Default::default(),
        PathBuf::new(),
        PathBuf::new(),
        Arc::new(crate::NoEvents),
        dir.clone(),
        dir,
        Box::new(Vec::new),
    );
    p.store.lock().unwrap().set_status(t, "running").unwrap();
    live
}

/// The device sync, in one step: `to` takes every op `from` wrote, names `from`'s key as the owner of its threads, and
/// tells `to`'s channel rows came, as the device sync does.
fn sync(from: &Pc, to: &Pc) {
    let (device, ops) = {
        let s = from.store.lock().unwrap();
        let d = s.mem_device().unwrap();
        let ops = s.mem_ops_since(&d, 0).unwrap();
        (d, ops)
    };
    let s = to.store.lock().unwrap();
    s.mem_apply(&ops).unwrap();
    let key = from.key.to_hex();
    s.key_thread_owners(|d| (d == device).then(|| key.clone()))
        .unwrap();
    drop(s);
    if let Some(env) = to.peers.env() {
        env.synced();
    }
}

/// A thread on `p` with the person's first line in it: its id and portable id.
fn thread_on(p: &Pc) -> (i64, String) {
    let s = p.store.lock().unwrap();
    let t = s.create_thread("Fix the form", "claude", None).unwrap();
    s.add_message(t, "user", "text", "fix the form").unwrap();
    s.log_linked_conversations().unwrap();
    let uid = s.sync_uid("thread", &t.to_string()).unwrap();
    (t, uid)
}

fn copy_of(p: &Pc, uid: &str) -> i64 {
    (p.store.lock().unwrap().thread_with_uid(uid).unwrap()).expect("the copy is here")
}

/// A window that reads its thread again from the store on each end it is told, as the app's does: what the channel
/// says then of the runs it shows live, the stored rows it leaves out ([`EnvHandle::live_uids`]).
#[derive(Default)]
struct Rereads {
    env: std::sync::OnceLock<EnvHandle>,
    left_out: Mutex<Vec<BTreeSet<String>>>,
}

impl crate::Events for Rereads {
    fn emit(&self, topic: &str, payload: Value) {
        let end = matches!(payload["event"]["type"].as_str(), Some("done" | "exit"));
        if let (true, true, Some(env)) = (topic == "thread://event", end, self.env.get()) {
            let copy = payload["thread_id"].as_i64().unwrap_or_default();
            self.left_out.lock().unwrap().push(env.live_uids(copy));
        }
    }
}

fn text(d: &str) -> AgentEvent {
    AgentEvent::Text {
        delta: d.into(),
        phase: None,
    }
}

fn end() -> AgentEvent {
    AgentEvent::Done {
        summary: String::new(),
    }
}

async fn until(what: &str, done: impl FnMut() -> bool) {
    until_within(what, WAIT, done).await
}

async fn until_within(what: &str, wait: Duration, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + wait;
    while !done() {
        assert!(Instant::now() < end, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn leaving_a_remote_turn_releases_its_stream_before_reopening() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let window = window_of(&here);
    let copy = copy_of(&laptop, &uid);
    let first = here.watch_thread(copy);
    let second = here.watch_thread(copy);
    until("watch started", || there.watched.load(SeqCst) == 1).await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Reading")).await.unwrap();
    until("live words", || window.text(copy) == "Reading").await;
    drop(first);
    second.check();
    tx.send(text(" now")).await.unwrap();
    until("second window still live", || {
        window.text(copy) == "Reading now"
    })
    .await;
    assert!(!window.ended(copy));
    assert_eq!(here.watching(), 1);
    drop(second);
    until("watch stopped", || there.watched.load(SeqCst) == 0).await;
    two_passes(&here).await;
    assert!(
        window.ended(copy),
        "the renderer still holds an unfinished stream"
    );
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    sync(&studio, &laptop);
    let _again = here.watch_thread(copy);
    until("watch reattached", || there.watched.load(SeqCst) == 1).await;
    assert!(here.live_uids(copy).is_empty());
}

/// The laptop holds the studio's thread open before its turn starts, the phone opens it mid-turn: each shows the
/// words as they come, the same turn in the end (a step and the words after it included), and the turn's end only
/// once the device sync has brought its messages, so the finished turn shows once. Closing the windows lets every
/// watch go, there and here.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_running_on_another_computer_streams_here_from_the_start_and_from_mid_turn_alike()
{
    let net = MemNetwork::new();
    let (laptop, studio, phone) = (pc("Laptop", &net), pc("Studio", &net), pc("Phone", &net));
    circle(&[&laptop, &studio, &phone]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    sync(&studio, &phone);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let (here, far) = (start(&laptop), start(&phone));
    let (lw, pw) = (window_of(&here), window_of(&far));
    let (lc, pcopy) = (copy_of(&laptop, &uid), copy_of(&phone, &uid));

    let held = here.watch_thread(lc);
    assert_eq!(here.watching(), 1);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    let wrote = Instant::now();
    tx.send(text("Reading ")).await.unwrap();
    until("the laptop shows the first words", || {
        lw.text(lc) == "Reading "
    })
    .await;
    let painted = (lw.of(lc).into_iter())
        .find(|(_, e)| matches!(e, AgentEvent::Text { .. }))
        .unwrap()
        .0;
    eprintln!(
        "live: the first words reached the laptop's window {} ms after the studio's run wrote them",
        painted.duration_since(wrote).as_millis()
    );
    tx.send(text("the form.")).await.unwrap();
    until("the laptop shows the next words", || {
        lw.text(lc) == "Reading the form."
    })
    .await;

    let opened = far.watch_thread(pcopy);
    until(
        "the phone, opened mid-turn, shows what was said so far",
        || pw.text(pcopy) == "Reading the form.",
    )
    .await;
    let step: AgentEvent = serde_json::from_value(json!({"type": "step", "kind": "read",
        "label": "Read", "target": "src/form.tsx", "status": "done", "id": "toolu_1"}))
    .unwrap();
    for ev in [step, text("Fixed."), end()] {
        tx.send(ev).await.unwrap();
    }
    drop(tx);
    run.await.unwrap().unwrap();
    until("both show the whole turn", || {
        lw.text(lc) == "Reading the form.Fixed." && pw.text(pcopy) == "Reading the form.Fixed."
    })
    .await;
    assert_eq!(
        lw.shown(lc),
        pw.shown(pcopy),
        "from the start and from mid-turn, the same items"
    );
    assert_eq!(
        lw.shown(lc).len(),
        3,
        "the words, the step, the words after it"
    );

    // The turn's end waits for its messages: until the device sync brings them, the window keeps the live turn and
    // leaves the stored copies of its messages out.
    assert!(
        !lw.ended(lc) && !pw.ended(pcopy),
        "no end before the messages"
    );
    assert!(!here.live_uids(lc).is_empty());
    sync(&studio, &laptop);
    sync(&studio, &phone);
    until(
        "each window hears the end once the messages are here",
        || lw.ended(lc) && pw.ended(pcopy),
    )
    .await;
    assert!(here.live_uids(lc).is_empty() && far.live_uids(pcopy).is_empty());

    drop(held);
    drop(opened);
    assert_eq!(
        (here.watching(), far.watching()),
        (0, 0),
        "no hold left here"
    );
    until("the studio serves no watch of its threads", || {
        there.watched.load(SeqCst) == 0
    })
    .await;
}

/// The link to the studio drops mid-turn: the laptop's window keeps what the live turn showed and reads the studio's
/// thread as off, never as running. The link comes back: the window shows the turn again, what it missed once, and the
/// thread runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_link_reads_as_off_and_coming_back_shows_what_was_missed_once() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the laptop reads the studio's thread as running", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Reading ")).await.unwrap();
    until("the laptop shows the first words", || {
        lw.text(lc) == "Reading "
    })
    .await;

    let lives = lw.told(LIVE_EVENT);
    net.cut(laptop.key, studio.key);
    until("the laptop reads the thread as off", || {
        here.live_status(lc).as_deref() == Some(OFF)
    })
    .await;
    // Contract change: the live turn used to end on screen here, and the window read the thread again from the store,
    // which has none of a reply still being written: the thread went blank. What it showed stays now, and the window
    // says that computer is off.
    assert!(!lw.ended(lc), "what the live turn showed stays on screen");
    assert_eq!(lw.text(lc), "Reading ", "its words too");
    assert!(lw.told(LIVE_EVENT) > lives, "the window is told");
    tx.send(text("the form.")).await.unwrap();
    until(
        "the studio kept the words said while the link was down",
        || {
            let s = studio.store.lock().unwrap();
            (s.messages(t, 0, 100).unwrap().iter()).any(|m| m.body.contains("the form."))
        },
    )
    .await;

    assert!(net.mend(laptop.key, studio.key));
    until(
        "back, the laptop shows the turn with what it missed",
        || lw.text(lc) == "Reading the form.",
    )
    .await;
    until("and reads the thread as running again", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    sync(&studio, &laptop);
    until("the turn ends here", || lw.ended(lc)).await;
    let words: Vec<String> = (lw.of(lc).into_iter())
        .filter_map(|(_, e)| match e {
            AgentEvent::Text { delta, .. } => Some(delta),
            _ => None,
        })
        .collect();
    assert_eq!(
        words.concat().matches("the form.").count(),
        1,
        "what was missed came once: {words:?}"
    );
}

/// A computer removed from the studio's circle mid-turn gets no later piece of the turn it watched, at once and not at
/// its next reconnect: the studio's node still carries its frames here (the removal is the channel's own gate). Control:
/// before the removal it got the turn's words; the phone, still in the circle, gets the words after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computer_removed_from_the_circle_mid_turn_gets_no_later_piece() {
    let net = MemNetwork::new();
    let (laptop, studio, phone) = (pc("Laptop", &net), pc("Studio", &net), pc("Phone", &net));
    circle(&[&laptop, &studio, &phone]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    sync(&studio, &phone);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let (here, far) = (start(&laptop), start(&phone));
    let (lw, pw) = (window_of(&here), window_of(&far));
    let (lc, pcopy) = (copy_of(&laptop, &uid), copy_of(&phone, &uid));
    let (_a, _b) = (here.watch_thread(lc), far.watch_thread(pcopy));
    until("the studio serves both watches", || {
        there.watched.load(SeqCst) == 2
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Before ")).await.unwrap();
    until("control: both show the words before the removal", || {
        lw.text(lc) == "Before " && pw.text(pcopy) == "Before "
    })
    .await;

    // The studio removes the laptop (this wakes its channel). A pass under way when the removal lands ends after it
    // with the circle as it was: the watches are read from a pass begun after.
    studio
        .peers
        .with(|m| {
            let me = m.identity().clone();
            let mut c = m.social.circle().unwrap().clone();
            assert!(c.remove(&me, &laptop.key, vec![], 3).unwrap());
            assert!(m.social.set_circle(c.entries()));
            Ok(())
        })
        .unwrap();
    two_passes(&there).await;
    let served = there.watched.load(SeqCst);
    tx.send(text("after.")).await.unwrap();
    until(
        "control: the phone shows the words after the removal",
        || pw.text(pcopy) == "Before after.",
    )
    .await;
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    // Everything the studio sent the laptop before this answer has been read there once the laptop makes a pass after.
    let no = tokio::task::block_in_place(|| here.call(studio.key, "env_describe", json!({}), WAIT));
    two_passes(&here).await;
    assert_eq!(
        lw.text(lc),
        "Before ",
        "the removed laptop got nothing after"
    );
    assert!(
        !lw.of(lc)
            .iter()
            .any(|(_, e)| matches!(e, AgentEvent::Text { delta, .. } if delta.contains("after"))),
        "{:?}",
        lw.of(lc)
    );
    assert_eq!(
        no.map_err(|r| r.code),
        Err("forbidden".into()),
        "the studio answers the laptop nothing now"
    );
    assert_eq!(
        served, 1,
        "the laptop's watch went in the pass after the removal"
    );
}

/// The laptop removes the studio from its own circle mid-turn while a thread of the studio's is open here: from the
/// pass after, nothing the studio sends for that watch counts here (no word reaches the window, no cursor goes back),
/// the live turn ends on screen, the thread no longer reads the studio's status, and the laptop holds no watch on the
/// studio. Controls: before the removal the window showed the turn's words; after it the studio still serves the
/// laptop's watch and still pushes to it, and the laptop drops what arrives.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computer_removed_here_mid_turn_streams_nothing_more_to_this_window() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    until("the laptop reads the studio's thread as running", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Before ")).await.unwrap();
    until(
        "control: the window shows the words before the removal",
        || lw.text(lc) == "Before ",
    )
    .await;
    assert_eq!(
        here.watches.load(SeqCst),
        2,
        "control: the laptop watches the studio's shell and its thread"
    );

    laptop
        .peers
        .with(|m| {
            let me = m.identity().clone();
            let mut c = m.social.circle().unwrap().clone();
            assert!(c.remove(&me, &studio.key, vec![], 3).unwrap());
            assert!(m.social.set_circle(c.entries()));
            Ok(())
        })
        .unwrap();
    two_passes(&here).await;
    let heard = lw.of(lc).len();
    let dropped = here.dropped.load(SeqCst);
    let after = || -> Vec<AgentEvent> {
        (lw.of(lc).into_iter().skip(heard))
            .map(|(_, e)| e)
            .collect()
    };
    let said = |evs: &[AgentEvent]| {
        evs.iter()
            .any(|e| matches!(e, AgentEvent::Text { delta, .. } if delta.contains("after")))
    };
    tx.send(text("after.")).await.unwrap();
    until(
        "control: the studio still pushes the turn here (dropped, or shown)",
        || here.dropped.load(SeqCst) > dropped || said(&after()),
    )
    .await;
    assert_eq!(
        there.watched.load(SeqCst),
        1,
        "control: the studio still serves the watch"
    );
    let after = after();
    assert!(
        !said(&after),
        "no word of the studio's after the removal: {after:?}"
    );
    assert!(lw.ended(lc), "the live turn ended on screen");
    assert_eq!(
        here.live_status(lc),
        None,
        "the thread no longer reads the studio's status"
    );
    assert!(here.live_uids(lc).is_empty());
    assert_eq!(
        here.watches.load(SeqCst),
        0,
        "the laptop holds no watch on the studio"
    );
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
}

/// `p` restarts as the other computers see it: its channel opens again and serves none of the watches it served. The
/// link to it drops and comes back after ([`MemNetwork::cut`], [`MemNetwork::mend`]): touching its machine would
/// redial a link cut before.
fn restart(p: &Pc) {
    (p.peers.with(|m| m.set_tap(Arc::default()))).unwrap();
}

/// The ids of the watches `env`'s computer serves `to`, shells and threads, as its last pass left them.
fn served_to(env: &EnvHandle, to: KeyId) -> BTreeSet<u64> {
    (env.ledger.lock().unwrap().served.iter())
        .filter(|(k, _)| *k == to)
        .map(|(_, id)| *id)
        .collect()
}

/// The studio restarts while its thread is open here and idle (back, it serves none of the watches it served and tells
/// the laptop each is over, and the link drops and comes back): the laptop watches again, so the studio's next turn
/// streams here. Controls: the studio served the laptop's watch before the restart, and none of the watches it served
/// after it. A cursor of the laptop's that reaches the studio after the link came back is answered with the end too;
/// the case where it is lost is `a_watch_whose_cursor_is_lost_after_the_link_comes_back_is_watched_again`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computer_that_restarts_while_its_thread_is_open_here_and_idle_is_watched_again() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("control: the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;

    // The studio used to serve nothing until the laptop's cursor came; it now ends the old watches itself, and the
    // laptop watches again at once, so what holds after the restart is that none of the old watches is served.
    let old = served_to(&there, laptop.key);
    assert!(!old.is_empty(), "control: the studio served the laptop");
    restart(&studio);
    until(
        "control: the studio serves none of the watches it served",
        || served_to(&there, laptop.key).is_disjoint(&old),
    )
    .await;
    net.cut(laptop.key, studio.key);
    assert!(net.mend(laptop.key, studio.key));
    until("the laptop watches the studio's thread again", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("After the restart.")).await.unwrap();
    until("the studio's next turn streams here", || {
        lw.text(lc) == "After the restart."
    })
    .await;
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
}

/// The studio restarts mid-turn while its thread is open here, and the turn does not survive the restart (it ends,
/// with the link down, with nothing of it reaching the laptop, and a watch that starts after it never carries it): back,
/// what the window showed of the turn ends, the window reads the thread as stored, and the thread is watched again.
/// Controls: the window showed the turn's first words before the restart; the studio served none of its old watches
/// after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_going_when_its_computer_restarts_ends_on_screen_here() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Reading ")).await.unwrap();
    until("control: the window shows the turn's first words", || {
        lw.text(lc) == "Reading "
    })
    .await;

    // The studio used to serve nothing until the laptop's cursor came, so the turn ended unseen after the restart; it
    // now ends the old watches itself and the laptop watches again at once, joining a turn still going. So the link is
    // down through the restart and the turn's end, and what holds after the restart is that none of the old watches is
    // served.
    let old = served_to(&there, laptop.key);
    assert!(!old.is_empty(), "control: the studio served the laptop");
    net.cut(laptop.key, studio.key);
    restart(&studio);
    until(
        "control: the studio serves none of the watches it served",
        || served_to(&there, laptop.key).is_disjoint(&old),
    )
    .await;
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    assert!(net.mend(laptop.key, studio.key));
    until("the laptop watches the studio's thread again", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let heard: Vec<AgentEvent> = lw.of(lc).into_iter().map(|(_, e)| e).collect();
    assert!(
        lw.ended(lc),
        "the turn the restart lost ends on screen: {heard:?}"
    );
}

/// The studio discards its thread while it is open here: it ends its watch of it, and the laptop, told the thread is not
/// there when it asks again, holds no watch on it and waits on no retry for it. Control: the studio served the laptop's
/// watch of the thread before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_discarded_on_its_computer_while_open_here_is_let_go_there_and_here() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until(
        "control: the studio serves the laptop's watch of its thread",
        || there.watched.load(SeqCst) == 1,
    )
    .await;

    studio.store.lock().unwrap().discard_thread(t).unwrap();
    // The studio sees the thread gone when it next reads its shell.
    let within = Duration::from_millis(2 * SHELL_EVERY_MS as u64) + WAIT;
    until_within(
        "the studio feeds its discarded thread no more",
        within,
        || there.watched.load(SeqCst) == 0,
    )
    .await;
    until(
        "the laptop holds only its watch of the studio's shell",
        || here.ledger.lock().unwrap().held.len() == 1,
    )
    .await;
    two_passes(&here).await;
    let passes = here.ledger.lock().unwrap().passes.clone();
    let last = passes.back().expect("a pass");
    assert!(
        !last.contains("a retry"),
        "nothing waits to ask for the discarded thread again: {last}"
    );
}

/// Waits for two whole passes of `env`'s channel after now, waking it: what was asked of it before has been done.
async fn two_passes(env: &EnvHandle) {
    let p = env.passes.load(SeqCst);
    // Looked at before each wake: the poll that sees the passes asks for no more (a wake left then ran one more pass).
    until("two passes of the channel", || {
        let done = env.passes.load(SeqCst) >= p + 2;
        if !done {
            env.wake.notify();
        }
        done
    })
    .await;
}

/// Two windows hold the same thread of the studio's open, the second from mid-turn: the laptop holds one watch of it,
/// the window hears each word once, and the run so far shows again for the window that opened it. Letting one hold go
/// keeps the watch for the other; letting both go ends it. Controls: one hold makes one watch; the second hold reads
/// the run so far.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_holds_on_one_thread_make_one_watch_and_each_word_comes_once() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let first = here.watch_thread(lc);
    until("control: one hold makes one watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Reading ")).await.unwrap();
    until("the window shows the first words", || {
        lw.text(lc) == "Reading "
    })
    .await;

    let heard = lw.of(lc).len();
    let second = here.watch_thread(lc);
    two_passes(&here).await;
    assert_eq!(
        here.watches.load(SeqCst),
        2,
        "the laptop watches the studio's shell and the thread once"
    );
    let again: Vec<AgentEvent> = (lw.of(lc).into_iter().skip(heard))
        .map(|(_, e)| e)
        .collect();
    assert_eq!(
        again,
        vec![end(), text("Reading ")],
        "control: the second hold reads the run so far"
    );
    // A link appends text until exit. The second hold's replay must be private.
    {
        let all = lw.0.lock().unwrap();
        let words: Vec<_> = all
            .iter()
            .filter(|(_, topic, p)| {
                topic == "thread://event"
                    && p["thread_id"] == lc
                    && p["event"]["delta"] == "Reading "
            })
            .collect();
        assert_eq!(words.len(), 2);
        assert!(words[0].2["watch_token"].is_null());
        assert!(words[1].2["watch_token"].is_u64());
        assert_eq!(words[1].2["watch_token"], second.token());
        assert_ne!(words[1].2["watch_token"], first.token());
        let visible = |hold: &ThreadWatch| {
            words
                .iter()
                .filter(|(_, _, p)| p["watch_token"].is_null() || p["watch_token"] == hold.token())
                .count()
        };
        assert_eq!(visible(&first), 1);
    }
    tx.send(text("the form.")).await.unwrap();
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    sync(&studio, &laptop);
    until("the turn ends here", || lw.ended(lc)).await;
    two_passes(&here).await;
    let said = (lw.of(lc).into_iter())
        .filter(|(_, e)| matches!(e, AgentEvent::Text { delta, .. } if delta.contains("the form.")))
        .count();
    assert_eq!(said, 1, "each word comes once");

    drop(first);
    two_passes(&here).await;
    assert_eq!(
        (here.watches.load(SeqCst), there.watched.load(SeqCst)),
        (2, 1),
        "the other hold keeps the watch"
    );
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Again.")).await.unwrap();
    until("the next turn still streams here", || {
        lw.text(lc) == "Again."
    })
    .await;
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();

    drop(second);
    until("both holds gone, the studio serves no watch", || {
        there.watched.load(SeqCst) == 0
    })
    .await;
    until("and the laptop watches only the studio's shell", || {
        here.watches.load(SeqCst) == 1
    })
    .await;
}

/// Waits until `env`'s channel made no pass for 100 ms (a wake asked for before has been answered).
async fn quiet(env: &EnvHandle) {
    let end = Instant::now() + WAIT;
    loop {
        let p = env.passes.load(SeqCst);
        tokio::time::sleep(Duration::from_millis(100)).await;
        if env.passes.load(SeqCst) == p {
            return;
        }
        assert!(
            Instant::now() < end,
            "timed out: the channel never went quiet"
        );
    }
}

/// How soon the soonest thing a pass left its channel waiting on is due at `now` (ms since the epoch), from its ledger
/// line ("<at>: feeds in 9950 ms, a probe in 300 ms"): measured from the pass's own time, so an old line reads its
/// waits nearer. A wait already due, or one this cannot read, counts as 0. None when the pass waits on nothing.
fn due_in(pass: &str, now: i64) -> Option<u64> {
    let Some((at, waits)) = pass.split_once(": ") else {
        return Some(0);
    };
    let Ok(at) = at.parse::<i64>() else {
        return Some(0);
    };
    (waits.split(", ").filter(|w| !w.is_empty()))
        .map(|w| {
            let ms = (w.rsplit_once(" in "))
                .and_then(|(_, t)| t.strip_suffix(" ms")?.parse::<i64>().ok());
            ms.map_or(0, |ms| (at + ms - now).max(0) as u64)
        })
        .min()
}

/// Nothing due sooner than this reads as settled: the shell's own reread every 10 s is the only wait then.
const SETTLED_MS: u64 = 5_000;

/// Waits until every channel in `envs` is settled by its own schedule: no pass ran for 100 ms (a wake already asked,
/// or a message in flight, has had its pass), and the last pass, read after that, waits on nothing due sooner than
/// [`SETTLED_MS`] (no resend, probe, retry, look or time out). A count started then counts only what comes next.
async fn settled(envs: &[(&str, &EnvHandle)]) {
    let end = Instant::now() + WAIT;
    loop {
        let before: Vec<u64> = envs.iter().map(|(_, e)| e.passes.load(SeqCst)).collect();
        // wait: a pass a wake already asked for runs within milliseconds; silence is how it shows it has run.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let now = now_ms();
        let calm = envs.iter().all(|(_, e)| {
            let last = e.ledger.lock().unwrap().passes.back().cloned();
            last.is_some_and(|l| due_in(&l, now).is_none_or(|ms| ms >= SETTLED_MS))
        });
        let still = envs.iter().map(|(_, e)| e.passes.load(SeqCst)).eq(before);
        if calm && still {
            return;
        }
        assert!(
            Instant::now() < end,
            "timed out: the channels settle; {}",
            ledgers(envs)
        );
    }
}

/// The last passes of each channel and what each left it waiting on, for a failing count to say why it woke.
fn ledgers(envs: &[(&str, &EnvHandle)]) -> String {
    (envs.iter())
        .map(|(name, e)| {
            let passes = e.ledger.lock().unwrap().passes.clone();
            format!("{name}'s last passes: {passes:?}")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The helpers that settle a channel leave no wake of their own behind: after `two_passes` and `settled`, a channel with
/// nothing to do makes no pass. A wake asked on the poll that already saw its passes ran one more pass right after, and
/// a count started then took it as the channel's own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_settling_helpers_leave_no_wake_behind() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let here = start(&laptop);
    let there = start(&studio);
    settled(&[("laptop", &here), ("studio", &there)]).await;
    for round in 0..5 {
        two_passes(&here).await;
        settled(&[("laptop", &here), ("studio", &there)]).await;
        let p = here.passes.load(SeqCst);
        // wait: what is counted is what the channel does on its own, so real time has to pass.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let extra = here.passes.load(SeqCst) - p;
        assert_eq!(
            extra,
            0,
            "round {round}: {extra} passes after the helpers; {}",
            ledgers(&[("laptop", &here), ("studio", &there)])
        );
    }
}

#[test]
fn due_in_reads_the_nearest_wait_of_a_pass_from_now() {
    assert_eq!(
        due_in("1000: feeds in 9950 ms, a probe in 300 ms", 1000),
        Some(300)
    );
    assert_eq!(
        due_in("1000: feeds in 9950 ms, a held end in 9800 ms", 1000),
        Some(9800)
    );
    // Measured from the pass's own time: a line 200 ms old has its waits 200 ms nearer.
    assert_eq!(
        due_in("1000: a time out in 40 ms, a look in 500 ms", 1200),
        Some(0)
    );
    assert_eq!(due_in("1000: feeds in 9950 ms", 1200), Some(9750));
    assert_eq!(
        due_in("1000: feeds in -3 ms", 1000),
        Some(0),
        "a wait already due"
    );
    // What this cannot read counts as due now: unread is not calm.
    assert_eq!(
        due_in("1000: feeds in 9950 ms, something new", 1000),
        Some(0)
    );
    assert_eq!(due_in("no time: feeds in 9950 ms", 1000), Some(0));
    assert_eq!(due_in("garbled", 1000), Some(0));
    // Control: a pass that waits on nothing.
    assert_eq!(due_in("1000: ", 1000), None);
}

/// Twenty words of a turn, each sent once, `gap` ms apart (each its own event, not one batch of text); the turn's end
/// is the caller's.
async fn words(tx: &mpsc::Sender<AgentEvent>, gap: u64) {
    for i in 0..20 {
        tx.send(text(&format!("w{i} "))).await.unwrap();
        // wait: a real pump's words come apart in time (callers pass 3 or 60 ms), each its own event.
        tokio::time::sleep(Duration::from_millis(gap)).await;
    }
}

/// What watching costs a run: with the node up and no other computer in the circle, a run's events wake no pass of
/// the channel and look up no uid; with a computer in the circle and no thread of it watched, a run's words wake no
/// pass either (at most one, the shell's own reread now and then), only its start and its end do (the shell the other
/// computer watches moved). Controls: a watcher of the thread here has its uids looked up; with a computer in the
/// circle, the run's end wakes the channel.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_pays_for_watching_only_what_a_watcher_needs() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    (studio.peers.with_quiet(|m| m.go_online())).unwrap();
    let (t, uid) = thread_on(&studio);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    two_passes(&there).await;
    quiet(&there).await;
    let costs = || (there.passes.load(SeqCst), live.taps.lookups.load(SeqCst));

    let was = costs();
    let (tx, rx) = mpsc::channel(32);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    words(&tx, 3).await;
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let now = costs();
    assert_eq!(
        (now.0 - was.0, now.1 - was.1),
        (0, 0),
        "with no other computer, a run wakes no pass and looks up no uid"
    );

    let _w = live.taps.watch(t, Arc::new(|_| {}));
    let was = costs();
    let (tx, rx) = mpsc::channel(32);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    words(&tx, 3).await;
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    assert!(
        costs().1 > was.1,
        "control: a watcher of the thread has its uids looked up"
    );
    drop(_w);

    circle(&[&laptop, &studio]);
    sync(&studio, &laptop);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("the laptop reads the studio's shell", || {
        let ready = here.live_status(lc).is_some();
        if !ready {
            there.wake.notify();
        }
        ready
    })
    .await;
    // Wait until both channels settle (no pending INIT_RETRY handshake look or shell reread due in the window).
    settled(&[("laptop", &here), ("studio", &there)]).await;
    let (tx, rx) = mpsc::channel(32);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    // Contract change: the run's first word used to wake no pass. A run that starts is a boundary now (the thread it
    // runs in moved to running, and the shell the laptop watches says so at once), so its words are counted after it.
    let before_start = there.passes.load(SeqCst);
    tx.send(text("Reading ")).await.unwrap();
    until("the studio heard the run start", || {
        there.passes.load(SeqCst) > before_start
    })
    .await;
    settled(&[("laptop", &here), ("studio", &there)]).await;
    let was = costs();
    words(&tx, 3).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let woke = there.passes.load(SeqCst) - was.0;
    assert!(
        woke <= 1,
        "with no thread watched, a run's words wake no pass: {woke}; {}",
        ledgers(&[("laptop", &here), ("studio", &there)])
    );
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    until("control: the run's end wakes the channel", || {
        there.passes.load(SeqCst) > was.0 + woke
    })
    .await;
}

/// A turn streaming here reads the store only when what the window reads may have moved (a shell item, a watch, a held
/// end): its words, each its own item, read nothing, and passes with no end held read nothing. Control: the words
/// show, each item apart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_streaming_here_reads_the_store_only_when_what_it_shows_may_move() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let (tx, rx) = mpsc::channel(32);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("w ")).await.unwrap();
    until("the laptop reads the thread as running", || {
        lw.text(lc) == "w " && here.live_status(lc).as_deref() == Some("running")
    })
    .await;
    // Counted from a settled schedule, not 100 ms of silence. A CI run read the store once here (twice seen, cause not
    // found): the message prints both channels' last passes so the next one names it.
    settled(&[("laptop", &here), ("studio", &there)]).await;

    let (reads, items) = (here.reads.load(SeqCst), lw.of(lc).len());
    words(&tx, 60).await;
    until("control: the words show", || lw.text(lc).ends_with("w19 ")).await;
    two_passes(&here).await;
    two_passes(&here).await;
    let (read, heard) = (here.reads.load(SeqCst) - reads, lw.of(lc).len() - items);
    assert!(heard >= 10, "control: the words came apart: {heard}");
    assert_eq!(
        read,
        0,
        "the words and the passes read the store {read} times; {}",
        ledgers(&[("laptop", &here), ("studio", &there)])
    );
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
}

/// Two runs going in one thread (two Pilots answering) when the link comes back: the window ends what it showed once
/// and shows both runs so far again, not only the last one. Control: both showed before the link dropped.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_runs_going_in_one_thread_both_show_again_when_the_link_comes_back() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let both = |s: &str| s.contains("Ada says ") && s.contains("Bo says ");
    studio
        .store
        .lock()
        .unwrap()
        .set_status(t, "running")
        .unwrap();
    (live.keep_member_event(t, "run-ada", "mate:ada", &text("Ada says "))).unwrap();
    (live.keep_member_event(t, "run-bo", "mate:bo", &text("Bo says "))).unwrap();
    until("control: both runs show", || both(&lw.text(lc))).await;
    until("control: the laptop reads the thread as running", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;

    net.cut(laptop.key, studio.key);
    // Contract change: the live turns used to end on screen here. What they showed stays now.
    until("the laptop reads the thread as off", || {
        here.live_status(lc).as_deref() == Some(OFF)
    })
    .await;
    assert!(!lw.ended(lc), "what both runs showed stays on screen");
    let heard = lw.of(lc).len();
    assert!(net.mend(laptop.key, studio.key));
    until("back, the window shows both runs so far again", || {
        lw.of(lc).len() > heard && both(&lw.text(lc))
    })
    .await;
}

/// The laptop reads the studio's shell, which names a thread of the studio's, before the device sync brings its copy:
/// once the copy is here and the sync says so, it reads the status the studio says. Control: the laptop read the shell
/// before the copy came.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_that_comes_after_its_computers_shell_named_it_reads_that_computers_status() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    studio
        .store
        .lock()
        .unwrap()
        .set_status(t, "running")
        .unwrap();
    let _there = start(&studio);
    let here = start(&laptop);
    until("control: the laptop read the studio's shell", || {
        here.reads.load(SeqCst) > 0
    })
    .await;
    quiet(&here).await;

    sync(&studio, &laptop);
    let lc = copy_of(&laptop, &uid);
    here.synced();
    until("the copy reads the studio's status", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;
}

/// A window reads the thread again on each end the channel tells it, while the channel's own thread goes on: opened
/// mid-turn, the stored rows it leaves out then are already those of the run it is about to show live, and once that
/// run's end is told, no longer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_end_told_to_the_window_comes_after_what_it_leaves_out_moved() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    // The studio's channel passed with its engine attached: its every-thread tap hears the run.
    two_passes(&there).await;
    (live.keep_member_event(t, "run-1", "mate:ada", &text("Reading the form."))).unwrap();
    // A step after the words: they are no longer the reply being written, so the device sync carries them.
    let step = json!({ "type": "step", "kind": "read", "label": "Read", "target": "form.tsx", "status": "done" });
    let step: AgentEvent = serde_json::from_value(step).unwrap();
    (live.keep_member_event(t, "run-1", "mate:ada", &step)).unwrap();
    let row = {
        let s = studio.store.lock().unwrap();
        let said = (s.messages(t, 0, 100).unwrap().into_iter())
            .find(|m| m.body.contains("Reading the form."));
        s.message_uid(said.expect("the words are kept").id)
            .unwrap()
            .expect("with their uid")
    };
    sync(&studio, &laptop);
    let here = start(&laptop);
    let w = Arc::new(Rereads::default());
    here.attach(Side {
        taps: Arc::default(),
        events: w.clone(),
        waiting: Box::new(Vec::new),
    });
    let _ = w.env.set(here.clone());
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("opened mid-turn, the window reads the thread again", || {
        w.left_out.lock().unwrap().len() == 1
    })
    .await;
    assert!(
        w.left_out.lock().unwrap()[0].contains(&row),
        "the run about to show live is left out of what it reads"
    );

    live.member_run_ended(t, "run-1");
    sync(&studio, &laptop);
    until("the run's end is told", || {
        w.left_out.lock().unwrap().len() == 2
    })
    .await;
    assert!(
        !w.left_out.lock().unwrap()[1].contains(&row),
        "a run whose end is told is read from the store"
    );
}

/// The laptop's network restarts while it holds the studio's thread open (its watch goes with no word to the studio),
/// and then its window closes: the laptop stops the old watch once the link is up, so the studio serves its new watch
/// only, and once that goes too a run's words wake the studio's channel no more. Controls: the studio fed the laptop's
/// watch before the restart; the laptop watched the thread again after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watcher_whose_network_restarted_is_fed_its_old_watch_no_more() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    // A call before the watch: the laptop's ids after its restart do not line up with the studio's old feeds by chance.
    (here.call(studio.key, "env_describe", json!({}), WAIT)).unwrap();
    let held = here.watch_thread(lc);
    until("control: the studio feeds the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;

    let old = here.ledger.lock().unwrap().held.clone();

    restart(&laptop);
    // The studio used to feed the old watch until its first push; the laptop now stops it itself once the link is up
    // (`a_computer_whose_network_starts_again_stops_the_watches_of_its_old_network`), so it never serves two.
    until(
        "control: the laptop watches the thread again, and the studio serves that only",
        || {
            let holds: BTreeSet<u64> = (here.ledger.lock().unwrap().held.iter())
                .filter(|(k, _)| *k == studio.key)
                .map(|(_, id)| *id)
                .collect();
            let serves: BTreeSet<u64> = (there.ledger.lock().unwrap().served.iter())
                .filter(|(k, _)| *k == laptop.key)
                .map(|(_, id)| *id)
                .collect();
            let fresh = old.iter().all(|(_, id)| !holds.contains(id));
            fresh && serves == holds && there.watched.load(SeqCst) == 1
        },
    )
    .await;
    drop(held);
    until("the laptop let its new watch go", || {
        there.watched.load(SeqCst) == 0
    })
    .await;
    let (tx, rx) = mpsc::channel(32);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Reading ")).await.unwrap();
    quiet(&there).await;
    let was = there.passes.load(SeqCst);
    words(&tx, 3).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let woke = there.passes.load(SeqCst) - was;
    assert!(woke <= 1, "a run's words wake no pass: {woke}");
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
}

/// Answers no call: a watcher in a test that serves nothing.
struct Refuses;

impl Serve for Refuses {
    fn call(&self, _: &str, _: &Value) -> Result<Value, Refusal> {
        Err(Refusal::new("unknown_command", "Nothing here."))
    }
}

/// Read the requests at their destination before the host can accept or refuse them.
fn requests(p: &Pc, watcher: KeyId) -> impl FnMut() -> Vec<(String, Value)> {
    let (_, mut ch, _) = p.peers.with_quiet(|m| m.env_channel()).unwrap();
    let mut ep = Endpoint::new();
    move || {
        ep.pump(&mut *ch, &Refuses, &[watcher]);
        ep.notes()
            .into_iter()
            .filter_map(|n| match n {
                Note::Watch { method, args, .. } => Some((method, args)),
                _ => None,
            })
            .collect()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_watch_waits_for_the_owner_even_when_the_writer_has_a_key() {
    let net = MemNetwork::new();
    let (laptop, studio, phone) = (pc("Laptop", &net), pc("Studio", &net), pc("Phone", &net));
    circle(&[&laptop, &studio, &phone]);
    let (t, uid) = thread_on(&studio);
    let (_, closed) = thread_on(&studio);
    sync(&studio, &phone);
    for u in [&uid, &closed] {
        let copy = copy_of(&phone, u);
        phone
            .store
            .lock()
            .unwrap()
            .add_message(copy, "user", "text", "check it")
            .unwrap();
    }
    // The phone's replies arrive before the studio's thread records.
    sync(&phone, &laptop);
    let copy = copy_of(&laptop, &uid);
    let provisional_cursor = {
        let s = laptop.store.lock().unwrap();
        let guess = s.thread_owner(copy).unwrap().unwrap();
        assert!(!guess.confirmed);
        assert_eq!(guess.key, Some(phone.key.to_hex()));
        s.message_uid(s.messages(copy, 0, 1).unwrap()[0].id)
            .unwrap()
            .unwrap()
    };
    let mut writer = requests(&phone, laptop.key);
    let mut owner = requests(&studio, laptop.key);
    let here = start(&laptop);
    window_of(&here);
    let (mut phone_calls, mut studio_calls) = (vec![], vec![]);
    until("both shells receive watches", || {
        phone_calls.extend(writer());
        studio_calls.extend(owner());
        !phone_calls.is_empty() && !studio_calls.is_empty()
    })
    .await;
    let _held = here.watch_thread(copy);
    let dropped = here.watch_thread(copy_of(&laptop, &closed));
    two_passes(&here).await;
    let shell = [(SHELL_WATCH.to_string(), json!({}))];
    phone_calls.extend(writer());
    studio_calls.extend(owner());
    assert_eq!(
        phone_calls, shell,
        "the writer must not get a thread UID or cursor"
    );
    assert_eq!(studio_calls, shell);
    let reads = here.reads.load(SeqCst);
    two_passes(&here).await;
    assert_eq!(here.reads.load(SeqCst), reads, "no polling for ownership");
    drop(dropped);
    // The watch starts after the newest message at confirmation, including rows in that sync.
    let cursor = {
        let s = studio.store.lock().unwrap();
        let id = s.add_message(t, "user", "text", "one more").unwrap();
        s.message_uid(id).unwrap().unwrap()
    };
    assert_ne!(cursor, provisional_cursor);
    sync(&studio, &laptop);
    two_passes(&here).await;
    assert_eq!(
        owner(),
        [(
            THREAD_WATCH.to_string(),
            json!({"thread": uid, "after": cursor})
        )]
    );
    assert!(writer().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_watch_leaves_the_old_owner_and_waits_for_the_new_key() {
    watch_handover(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desktop_profile_read_failure_cannot_suppress_the_owner_key_wake() {
    watch_handover(true).await;
}

async fn watch_handover(broken_profile: bool) {
    let net = MemNetwork::new();
    let (laptop, studio, phone) = (pc("Laptop", &net), pc("Studio", &net), pc("Phone", &net));
    circle(&[&laptop, &studio, &phone]);
    studio.store.lock().unwrap().set_auto_thread_backfill(true);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let copy = copy_of(&laptop, &uid);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let mut next = requests(&phone, laptop.key);
    let here = start(&laptop);
    let window = window_of(&here);
    let _held = here.watch_thread(copy);
    until("the phone gets its shell watch", || !next().is_empty()).await;
    until("the studio serves the watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    live.keep_member_event(t, "run-1", "mate:ada", &text("Reading."))
        .unwrap();
    until("the studio's run shows", || window.text(copy) == "Reading.").await;

    // As in the core handover test, the owner's next thread op names its successor.
    let device = phone.store.lock().unwrap().mem_device().unwrap();
    rusqlite::Connection::open(studio._dir.path().join("sequence.db"))
        .unwrap()
        .execute(
            "INSERT INTO sync_thread_owner(id,device) VALUES(?1,?2)",
            rusqlite::params![t, device],
        )
        .unwrap();
    studio
        .store
        .lock()
        .unwrap()
        .rename_thread(t, "Handed over")
        .unwrap();
    sync(&studio, &laptop);
    let owner = laptop
        .store
        .lock()
        .unwrap()
        .thread_owner(copy)
        .unwrap()
        .unwrap();
    assert_eq!(owner.device, device);
    assert!(owner.confirmed && owner.key.is_none());
    two_passes(&here).await;
    assert!(window.ended(copy));
    until("the studio stops serving", || {
        there.watched.load(SeqCst) == 0
    })
    .await;
    assert!(next().is_empty());
    // The phone's circle binding can arrive without a single new memory operation.
    let entries = phone
        .peers
        .with_quiet(|m| {
            assert!(m.sync_bind(&device));
            Ok(m.social.circle().unwrap().entries().to_vec())
        })
        .unwrap();
    laptop
        .peers
        .with_quiet(|m| {
            assert!(m.social.set_circle(&entries));
            Ok(())
        })
        .unwrap();
    if broken_profile {
        laptop
            .store
            .lock()
            .unwrap()
            .set_kv("desktop.preferences", "{")
            .unwrap();
    }
    let mut pump = crate::peers::sync::Syncer::new(
        laptop.store.clone(),
        Arc::new(crate::NoEvents),
        laptop.peers.clone(),
        Default::default(),
    );
    pump.step().unwrap();
    assert_eq!(pump.stats().ops_applied, 0);
    let owner = laptop
        .store
        .lock()
        .unwrap()
        .thread_owner(copy)
        .unwrap()
        .unwrap();
    assert_eq!(owner.key, Some(phone.key.to_hex()));
    two_passes(&here).await;
    let calls = next();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, THREAD_WATCH);
    assert_eq!(calls[0].1["thread"], uid);
}

/// The laptop restarts (its ids start again) and watches the studio's shell under the id the studio still feeds an old
/// thread watch of the laptop's under: the new watch replaces every feed under that id, so none of the thread's items
/// arrives on it. Control: the old thread watch was fed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_watch_under_an_old_watchs_id_replaces_what_was_fed_under_it() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    // The laptop's channel, driven here as the app's would be.
    let (_, mut ch, _) = (laptop.peers.with_quiet(|m| m.env_channel())).unwrap();
    let mut ep = Endpoint::new();
    let pump = |ep: &mut Endpoint, ch: &mut Box<dyn Transport>| {
        ep.pump(&mut **ch, &Refuses, &[studio.key]);
        for n in ep.notes() {
            if let Note::Watch { from, id, .. } = n {
                let _ = ep.start(&mut **ch, from, id, Err(Refusal::new("unavailable", "")));
            }
        }
    };
    let args = json!({ "thread": uid, "after": null });
    let old = ep.watch(&mut *ch, studio.key, THREAD_WATCH, args).unwrap();
    until("control: the studio feeds the old thread watch", || {
        pump(&mut ep, &mut ch);
        there.watched.load(SeqCst) == 1
    })
    .await;

    let mut ep = Endpoint::new();
    let new = ep
        .watch(&mut *ch, studio.key, SHELL_WATCH, json!({}))
        .unwrap();
    assert_eq!(new, old, "the restarted laptop uses the old id again");
    until("the new watch replaces the old feed", || {
        pump(&mut ep, &mut ch);
        there.watched.load(SeqCst) == 0
    })
    .await;
    (live.keep_member_event(t, "run-1", "mate:ada", &text("Reading the form."))).unwrap();
    two_passes(&there).await;
    let mut items = vec![];
    until("the shell watch is answered", || {
        pump(&mut ep, &mut ch);
        items.extend(ep.notes());
        ep.take(new).is_some()
    })
    .await;
    two_passes(&there).await;
    pump(&mut ep, &mut ch);
    items.extend(ep.notes());
    assert!(
        !items.iter().any(|n| matches!(n, Note::Pushed { item, .. } if item.get("batches").is_some() || item.get("snapshot").is_some())),
        "no item of the thread arrives on the shell's watch: {items:?}"
    );
}

/// Passes `env`'s channel makes in a second from now.
async fn passes_in_a_second(env: &EnvHandle) -> u64 {
    let p = env.passes.load(SeqCst);
    // wait: what is counted is what the channel does while nothing happens, so a real second has to pass.
    tokio::time::sleep(Duration::from_secs(1)).await;
    env.passes.load(SeqCst) - p
}

/// A window opens a thread of the studio's and leaves it before the studio answers the watch: the watch is let go, and
/// the laptop's channel goes quiet, waiting on no answer it would not take. Controls: the watch was asked; a channel
/// with nothing to do makes no pass in a second.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_left_before_its_watch_is_answered_leaves_the_channel_quiet() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("the laptop reads the studio's shell", || {
        here.live_status(lc).is_some()
    })
    .await;
    quiet(&here).await;
    let idle = passes_in_a_second(&here).await;
    assert!(idle <= 1, "control: an idle channel makes no pass: {idle}");

    // The studio's channel answers nothing while its store is held.
    let (release, released) = std::sync::mpsc::channel::<()>();
    let (holding, held) = std::sync::mpsc::channel::<()>();
    let store = studio.store.clone();
    let holder = std::thread::spawn(move || {
        let _s = store.lock().unwrap();
        holding.send(()).unwrap();
        let _ = released.recv();
    });
    held.recv().unwrap();
    let opened = here.watch_thread(lc);
    until("control: the laptop asks to watch the thread", || {
        here.watches.load(SeqCst) == 2
    })
    .await;
    drop(opened);
    until("the laptop lets the watch go", || {
        here.watches.load(SeqCst) == 1
    })
    .await;
    drop(release);
    holder.join().unwrap();
    two_passes(&there).await;
    quiet(&there).await;
    let idle = passes_in_a_second(&here).await;
    assert!(
        idle <= 1,
        "the laptop's channel waits on nothing: {idle} passes"
    );
}

/// A step of a run: a boundary, so the shell of the computer running it is read again.
fn step() -> AgentEvent {
    let step = json!({ "type": "step", "kind": "read", "label": "Read", "target": "form.tsx", "status": "done" });
    serde_json::from_value(step).unwrap()
}

/// The laptop reads the studio's shell through several changes; the studio restarts and its thread's status moves
/// while it is away: back, the laptop reads at once what the studio says now, not what it said before the restart.
/// Control: the laptop read each change before the restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computer_that_restarts_is_read_as_it_is_after_the_restart() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    for status in ["waiting", "done", "failed"] {
        studio.store.lock().unwrap().set_status(t, status).unwrap();
        (live.keep_member_event(t, "run-1", "mate:ada", &step())).unwrap();
        until(&format!("control: the laptop reads {status}"), || {
            here.live_status(lc).as_deref() == Some(status)
        })
        .await;
    }

    let reads = there.reads.load(SeqCst);
    let old = here.ledger.lock().unwrap().held.clone();
    restart(&studio);
    until(
        "the studio, restarted, reads the laptop's shell again",
        || there.reads.load(SeqCst) > reads,
    )
    .await;
    // The laptop watches the restarted studio's shell again, and the studio serves that watch, before the status moves:
    // a watch started after it would read the new status itself, not through the link's return. A new watch: the one
    // from before the restart can still read as served in the studio's first pass after it.
    until(
        "the studio serves the laptop's new watch of its shell",
        || {
            let held = here.ledger.lock().unwrap().held.clone();
            let l = there.ledger.lock().unwrap();
            !held.is_empty()
                && held.is_disjoint(&old)
                && held
                    .iter()
                    .all(|(k, id)| *k == studio.key && l.served.contains(&(laptop.key, *id)))
        },
    )
    .await;
    studio
        .store
        .lock()
        .unwrap()
        .set_status(t, "running")
        .unwrap();
    net.cut(laptop.key, studio.key);
    assert!(net.mend(laptop.key, studio.key));
    // At once: well inside the studio's periodic reread of a watched shell, which would bring it anyway.
    let at_once = Duration::from_millis(SHELL_EVERY_MS as u64 / 2);
    until_within(
        "back, the laptop reads what the studio says now",
        at_once,
        || here.live_status(lc).as_deref() == Some("running"),
    )
    .await;
}

/// Two changes of the studio's shell, the second inside the window after the item that carried the first: the laptop
/// reads the second when the window ends, not at the studio's next reread of its shell. Control: it read the first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_shell_change_inside_the_window_reaches_the_watcher_when_the_window_ends() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("the laptop reads the studio's shell", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;
    studio
        .store
        .lock()
        .unwrap()
        .set_status(t, "waiting")
        .unwrap();
    (live.keep_member_event(t, "run-1", "mate:ada", &step())).unwrap();
    until("control: the laptop reads the first change", || {
        here.live_status(lc).as_deref() == Some("waiting")
    })
    .await;
    let at = Instant::now();
    studio.store.lock().unwrap().set_status(t, "done").unwrap();
    (live.keep_member_event(t, "run-1", "mate:ada", &step())).unwrap();
    until("the laptop reads the second", || {
        here.live_status(lc).as_deref() == Some("done")
    })
    .await;
    let took = at.elapsed();
    assert!(
        took < Duration::from_millis(SHELL_EVERY_MS as u64 / 4),
        "the second change waited {took:?}"
    );
}

/// A run that begins with words (no boundary yet) in a thread the studio's shell last read as done, the thread marked
/// running as a run starts: the laptop reads it as running at once, not at the studio's next reread of its shell.
/// Control: it read the thread as done before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_that_begins_with_words_reads_as_running_there_at_once() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    studio.store.lock().unwrap().set_status(t, "done").unwrap();
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("control: the laptop reads the thread as done", || {
        here.live_status(lc).as_deref() == Some("done")
    })
    .await;
    quiet(&there).await;

    let at = Instant::now();
    studio
        .store
        .lock()
        .unwrap()
        .set_status(t, "running")
        .unwrap();
    (live.keep_member_event(t, "run-1", "mate:ada", &text("Ada says "))).unwrap();
    until("the laptop reads the thread as running", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;
    let took = at.elapsed();
    assert!(
        took < Duration::from_millis(SHELL_EVERY_MS as u64 / 4),
        "the run's start waited {took:?}"
    );
}

/// A run streams here in a thread the studio's shell still calls done (a Pilot answering moves no status), and the
/// link to the studio drops: the thread reads off all the same, and what the run showed stays. Control: the shell
/// called the thread done while its words showed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_streaming_here_reads_off_when_its_computer_goes_while_its_shell_says_done() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    studio.store.lock().unwrap().set_status(t, "done").unwrap();
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    (live.keep_member_event(t, "run-ada", "mate:ada", &text("Ada says "))).unwrap();
    until("the words show", || lw.text(lc) == "Ada says ").await;
    two_passes(&there).await;
    two_passes(&here).await;
    assert_eq!(
        here.live_status(lc).as_deref(),
        Some("done"),
        "control: the shell calls the thread done"
    );

    net.cut(laptop.key, studio.key);
    until("the thread reads off", || {
        here.live_status(lc).as_deref() == Some(OFF)
    })
    .await;
    assert!(!lw.ended(lc), "what the run showed stays");
    assert_eq!(lw.text(lc), "Ada says ");
}

/// The studio restarts while the laptop watches its shell and holds its thread open, idle, with the link down; the link
/// comes back, and the laptop's first frames after it (its cursors, one per watch) are lost on the way, as a frame sent
/// on a session the studio no longer has is. The laptop watches again all the same (the studio tells it the old watches
/// are over, and a watch nobody serves has no sign of life in a few seconds), the studio serves the thread's watch again
/// and the laptop reads the status it says now. Controls: the frames were lost; the studio served none of its old
/// watches after its restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watch_whose_cursor_is_lost_after_the_link_comes_back_is_watched_again() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    studio.store.lock().unwrap().set_status(t, "done").unwrap();
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1 && here.live_status(lc).as_deref() == Some("done")
    })
    .await;

    let reads = there.reads.load(SeqCst);
    // The studio used to serve nothing until the laptop's cursor came; it now ends the old watches itself, and with
    // the link up the laptop would watch again at once, before the status below changed (which would then come at the
    // shell's next reread, up to 10 s). So the link is down through the restart, and what holds after the restart is
    // that none of the old watches is served.
    let old = served_to(&there, laptop.key);
    assert!(!old.is_empty(), "control: the studio served the laptop");
    net.cut(laptop.key, studio.key);
    restart(&studio);
    until(
        "control: the studio serves none of the watches it served",
        || served_to(&there, laptop.key).is_disjoint(&old) && there.reads.load(SeqCst) > reads,
    )
    .await;
    studio
        .store
        .lock()
        .unwrap()
        .set_status(t, "failed")
        .unwrap();
    net.lose(laptop.key, studio.key, seq_peer::env::CHANNEL, 2);
    assert!(net.mend(laptop.key, studio.key));
    until(
        "control: the laptop's first frames after the link came back are lost",
        || net.losing(laptop.key, studio.key, seq_peer::env::CHANNEL) == 0,
    )
    .await;
    until("the laptop watches the studio's thread again", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    until("and reads the status the studio says now", || {
        here.live_status(lc).as_deref() == Some("failed")
    })
    .await;
    drop(live);
}

/// The studio forgets the laptop's watches and the laptop hears no link event (iroh brings a restarted computer back on
/// a new connection with no word when the old one was dialed from here), and the ends the studio sends are lost on the
/// way, as a restarted app sends none: the laptop holds a thread watch nobody feeds. Heard from for [`KEEP_MS`], it asks
/// whether its watch is still served, is told it is over and watches again, so the studio's next turn streams here.
/// Controls: the studio served none of its old watches after the restart, and its ends were lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_held_watch_its_computer_forgot_with_no_link_event_is_watched_again() {
    forgotten_watch(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reopening_a_forgotten_watch_recovers_before_the_idle_ping() {
    forgotten_watch(true).await;
}

async fn forgotten_watch(reopen: bool) {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1 && here.ledger.lock().unwrap().held.len() == 2
    })
    .await;

    let old = served_to(&there, laptop.key);
    assert_eq!(
        old.len(),
        2,
        "control: the studio served the shell and the thread"
    );
    net.lose_data(studio.key, laptop.key, seq_peer::env::CHANNEL, old.len());
    restart(&studio);
    until(
        "control: the studio serves none of the watches it served, and its ends were lost",
        || {
            served_to(&there, laptop.key).is_disjoint(&old)
                && net.losing_data(studio.key, laptop.key, seq_peer::env::CHANNEL) == 0
        },
    )
    .await;
    let _second = reopen.then(|| here.watch_thread(lc));
    let within = if reopen {
        Duration::from_millis(2 * PROBE_MS as u64)
    } else {
        Duration::from_millis((KEEP_MS + PROBE_MS) as u64) + WAIT
    };
    until_within(
        "the laptop watches the studio's thread again",
        within,
        || there.watched.load(SeqCst) == 1,
    )
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("After the restart.")).await.unwrap();
    until("the studio's next turn streams here", || {
        lw.text(lc) == "After the restart."
    })
    .await;
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
}

/// The laptop holds the studio's shell and an idle thread open, and nothing moves there, past the time each watch asks
/// whether it is still served and the time it waits for an answer. `old`: the studio answers no shell watch's probe, as
/// one of an earlier version does. Neither watch is let go or asked again, and the thread's status never reads off.
async fn idle_watches_stay(old: bool) {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    studio
        .store
        .lock()
        .unwrap()
        .set_status(t, "running")
        .unwrap();
    sync(&studio, &laptop);
    let there = start(&studio);
    there.old.store(old, SeqCst);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watches", || {
        served_to(&there, laptop.key).len() == 2
            && here.live_status(lc).as_deref() == Some("running")
    })
    .await;
    let held = here.ledger.lock().unwrap().held.clone();
    let served = served_to(&there, laptop.key);
    assert_eq!(
        held.len(),
        2,
        "control: the laptop holds the shell and the thread"
    );

    let end =
        Instant::now() + Duration::from_millis((KEEP_MS + TICK_MS + PING_MS) as u64) + WAIT / 5;
    while Instant::now() < end {
        assert_eq!(here.ledger.lock().unwrap().held, held, "a watch was let go");
        assert_eq!(
            served_to(&there, laptop.key),
            served,
            "a watch was asked again"
        );
        assert_eq!(
            here.live_status(lc).as_deref(),
            Some("running"),
            "the status moved"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn idle_watches_served_stay_past_their_probes() {
    idle_watches_stay(false).await;
}

/// A computer of an earlier version answers no shell watch's probe: the laptop does not take that silence for a watch
/// nobody serves, so it does not let the shell go and ask again every 20 s, its statuses reading off meanwhile.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn idle_watches_stay_on_a_computer_that_answers_no_shell_probe() {
    idle_watches_stay(true).await;
}

/// The laptop's network starts again and its stops of the old network's watches do not go (each answered offline with
/// the link up, as iroh answers a frame on a connection that just closed while another lives), and the studio hears
/// no link event: the studio feeds the old watches, though nothing moves on them. Within [`IDLE_MS`] and a tick it
/// pushes each feed that sent nothing an empty item, the laptop answers each it does not hold with its stop, and the
/// studio serves only what the laptop holds. Controls: a stop was refused; right after the laptop watches again, the
/// studio still serves an old watch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watchers_old_network_feeds_go_with_no_link_event_and_nothing_moving() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watches", || {
        there.watched.load(SeqCst) == 1 && served_to(&there, laptop.key).len() == 2
    })
    .await;

    let old = served_to(&there, laptop.key);
    // The stops a network that started again sends as its link comes back (`ack`), not those answering a push.
    let refused = Arc::new(AtomicU64::new(0));
    let r = refused.clone();
    let stop = move |chan: &str, b: &[u8]| {
        let f: Value = serde_json::from_slice(b).unwrap_or_default();
        let hit = chan == seq_peer::env::CHANNEL && f["t"] == "unwatch" && f["ack"] == true;
        r.fetch_add(hit as u64, SeqCst);
        hit
    };
    // Its channels open again: its network starts again, as `restart` does.
    (laptop.peers.with(|m| m.set_refuse(Arc::new(stop)))).unwrap();
    let holds = || -> BTreeSet<u64> {
        (here.ledger.lock().unwrap().held.iter())
            .filter(|(k, _)| *k == studio.key)
            .map(|(_, id)| *id)
            .collect()
    };
    until(
        "control: the laptop watches the studio again, its stops refused",
        || {
            let h = holds();
            h.len() == 2 && h.is_disjoint(&old) && refused.load(SeqCst) > 0
        },
    )
    .await;
    two_passes(&there).await;
    assert!(
        !served_to(&there, laptop.key).is_disjoint(&old),
        "control: the studio still feeds an old watch"
    );
    let within = Duration::from_millis((IDLE_MS + TICK_MS) as u64) + WAIT;
    until_within(
        "the studio serves only what the laptop holds",
        within,
        || served_to(&there, laptop.key) == holds(),
    )
    .await;
}

/// The studio restarts quietly (no link event at the laptop) and every end it sends is lost: those of the watches it
/// served, and those answering the laptop's asks. Its empty items had kept the laptop's watches alive, so the laptop
/// had never asked it; they count as its answers all the same, so the silence after the restart lets each watch go,
/// and the laptop watches the studio again, shell and thread, within an ask's wait and its answer's.
/// Controls: the studio served none of its old watches after the restart, and refused its ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_quiet_restart_whose_ends_are_all_lost_is_recovered_from_its_silence() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watches", || {
        served_to(&there, laptop.key).len() == 2
    })
    .await;
    let idle = Duration::from_millis((IDLE_MS + TICK_MS) as u64) + WAIT;
    until_within(
        "control: an empty item came on each watch, so the laptop knows the studio answers asks",
        idle,
        || here.ledger.lock().unwrap().answers.len() == 2,
    )
    .await;

    let old = served_to(&there, laptop.key);
    let refused = Arc::new(AtomicU64::new(0));
    let r = refused.clone();
    let end = move |chan: &str, b: &[u8]| {
        let f: Value = serde_json::from_slice(b).unwrap_or_default();
        let hit = chan == seq_peer::env::CHANNEL && f["t"] == "end";
        r.fetch_add(hit as u64, SeqCst);
        hit
    };
    // Its channels open again: it restarts, as `restart` does.
    (studio.peers.with(|m| m.set_refuse(Arc::new(end)))).unwrap();
    until(
        "control: the studio serves none of its old watches, its ends refused",
        || served_to(&there, laptop.key).is_disjoint(&old) && refused.load(SeqCst) > 0,
    )
    .await;
    let holds = || -> BTreeSet<u64> {
        (here.ledger.lock().unwrap().held.iter())
            .filter(|(k, _)| *k == studio.key)
            .map(|(_, id)| *id)
            .collect()
    };
    let within = Duration::from_millis((KEEP_MS + TICK_MS + PING_MS) as u64) + WAIT;
    until_within(
        "the laptop watches the studio again, shell and thread",
        within,
        || {
            let h = holds();
            h.len() == 2 && h.is_disjoint(&old) && served_to(&there, laptop.key) == h
        },
    )
    .await;
}

/// A second window opens the studio's thread while a finished run's end waits for the device sync: it reads the run's
/// reply from what came live (the run's stored rows stay left out while its end is held), and the end comes once the
/// sync brings them. Control: the end was held.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_window_opened_while_a_runs_end_is_held_shows_its_reply() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _first = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Fixed.")).await.unwrap();
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    until("the reply shows", || lw.text(lc) == "Fixed.").await;
    two_passes(&here).await;
    assert!(!lw.ended(lc), "control: the run's end is held");
    assert!(
        !here.live_uids(lc).is_empty(),
        "its stored rows are left out"
    );

    let heard = lw.of(lc).len();
    let _second = here.watch_thread(lc);
    two_passes(&here).await;
    let again: Vec<AgentEvent> = (lw.of(lc).into_iter().skip(heard))
        .map(|(_, e)| e)
        .collect();
    assert_eq!(
        again,
        vec![end(), text("Fixed.")],
        "the second window reads the run's reply"
    );
    sync(&studio, &laptop);
    until("the run's end comes with the sync", || lw.ended(lc)).await;
}

/// The laptop's own network restarts while a run of the studio's streams into its window, and the run ends before the
/// laptop watches again (the link is down meanwhile): a watch that starts after the run's end never carries it, so the
/// window ends what it showed instead of keeping the run going for good. Control: the window showed the run's words.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_going_when_this_computers_network_restarts_ends_on_screen_here() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let (tx, rx) = mpsc::channel(16);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Reading ")).await.unwrap();
    until("control: the window shows the run's words", || {
        lw.text(lc) == "Reading "
    })
    .await;

    net.cut(laptop.key, studio.key);
    restart(&laptop);
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
    assert!(net.mend(laptop.key, studio.key));
    until("what the window showed of the run ends", || lw.ended(lc)).await;
}

/// Two runs going in one thread (two Pilots answering) when the laptop opens it: each comes as its run so far, and the
/// second does not take the first off the screen. Control: the studio serves the watch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_opened_with_two_runs_going_shows_both() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    // The studio's channel passed with its engine attached: its every-thread tap hears both runs.
    two_passes(&there).await;
    (live.keep_member_event(t, "run-ada", "mate:ada", &text("Ada says "))).unwrap();
    (live.keep_member_event(t, "run-bo", "mate:bo", &text("Bo says "))).unwrap();
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("control: the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    until("both runs show", || {
        let s = lw.text(lc);
        s.contains("Ada says ") && s.contains("Bo says ")
    })
    .await;
}

/// The laptop restarted and asks to watch the studio's thread under an id the studio still feeds an older watch under:
/// an item of that older watch gets to the laptop before the new watch's answer. The window shows nothing of it, so no
/// run of another watch sits in the thread for good. Control: an item of the watch after its answer shows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_watchs_item_that_crosses_a_new_watch_shows_nothing_in_its_window() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (_, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    // The studio's channel, driven here.
    let (_, mut ch, _) = (studio.peers.with_quiet(|m| m.env_channel())).unwrap();
    let mut ep = Endpoint::new();
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    let mut asked = None;
    until("the laptop asks to watch the thread", || {
        ep.pump(&mut *ch, &Refuses, &[laptop.key]);
        for n in ep.notes() {
            if let Note::Watch {
                from, id, method, ..
            } = n
            {
                match method == THREAD_WATCH {
                    true => asked = Some(id),
                    false => {
                        let no = Err(Refusal::new("unavailable", "Not now."));
                        let _ = ep.start(&mut *ch, from, id, no);
                    }
                }
            }
        }
        asked.is_some()
    })
    .await;
    let id = asked.unwrap();
    let words = |run: &str, said: &str| {
        json!({ "snapshot": { "run": run, "agent": "claude", "upto": 1,
            "events": [{ "type": "text", "delta": said }] } })
    };
    let old = seq_peer::env::Frame::Push {
        id,
        item: words("run-old", "Older words."),
    };
    let to = seq_peer::transport::Route::Peer(laptop.key);
    ch.send(&to, serde_json::to_vec(&old).unwrap()).unwrap();
    let page = json!({ "messages": [], "more": false });
    ep.start(&mut *ch, laptop.key, id, Ok(page)).unwrap();
    ep.push(&mut *ch, laptop.key, id, words("run-new", "Its own words."))
        .unwrap();
    until("control: the watch's own item shows", || {
        lw.text(lc).contains("Its own words.")
    })
    .await;
    assert!(
        !lw.text(lc).contains("Older words."),
        "nothing of the older watch shows: {:?}",
        lw.shown(lc)
    );
}

/// A window on the studio's thread closes while the link to the studio is down, so the laptop's stop does not go: the
/// studio serves the watch no more once the link is back. Control: it served the watch while the link was down.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_window_closed_while_its_computers_link_is_down_lets_its_watch_go_once_the_link_is_back()
{
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;

    net.cut(laptop.key, studio.key);
    let w = here.watches.load(SeqCst);
    drop(held);
    until("the laptop lets its watch go", || {
        here.watches.load(SeqCst) == w - 1
    })
    .await;
    two_passes(&there).await;
    assert_eq!(
        there.watched.load(SeqCst),
        1,
        "control: the studio serves it while the link is down"
    );
    assert!(net.mend(laptop.key, studio.key));
    until("the studio serves it no more once the link is back", || {
        there.watched.load(SeqCst) == 0
    })
    .await;
}

/// The laptop's stop for its watch of the studio's thread is lost on the way: the studio's next push for it is
/// answered with a stop, and the watch is served no more. Control: the stop was lost, and the studio still served it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watch_whose_stop_was_lost_is_stopped_at_its_next_push() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    quiet(&here).await;
    quiet(&there).await;

    net.lose(laptop.key, studio.key, seq_peer::env::CHANNEL, 1);
    drop(held);
    until("control: the laptop's stop is lost on the way", || {
        net.losing(laptop.key, studio.key, seq_peer::env::CHANNEL) == 0
    })
    .await;
    two_passes(&there).await;
    assert_eq!(
        there.watched.load(SeqCst),
        1,
        "control: the studio still serves the watch"
    );
    (live.keep_member_event(t, "run-1", "mate:ada", &text("Reading."))).unwrap();
    until("the studio's push is answered with a stop", || {
        there.watched.load(SeqCst) == 0
    })
    .await;
}

/// A window closes while the link to the studio is down, and the stop the laptop sends when the link comes back is lost
/// too: the studio pushes once to each thread watch of the laptop's when the link comes back, the laptop answers that
/// push with a stop, and the watch is served no more with no run of the thread needed. Control: the stop sent when the
/// link came back was lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_lost_as_the_link_comes_back_still_lets_the_watch_go() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;

    net.cut(laptop.key, studio.key);
    let w = here.watches.load(SeqCst);
    drop(held);
    until("the laptop lets its watch go", || {
        here.watches.load(SeqCst) == w - 1
    })
    .await;
    net.lose(laptop.key, studio.key, seq_peer::env::CHANNEL, 1);
    assert!(net.mend(laptop.key, studio.key));
    until(
        "control: the stop sent when the link came back is lost",
        || net.losing(laptop.key, studio.key, seq_peer::env::CHANNEL) == 0,
    )
    .await;
    until("the studio serves it no more", || {
        there.watched.load(SeqCst) == 0
    })
    .await;
}

/// The laptop's link to the studio is down and the studio's shell changes: the studio tries the push once and then
/// waits for the link to come back, its channel quiet meanwhile. Control: its channel took the change.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_shell_change_while_its_watcher_is_away_wakes_nothing_till_it_is_back() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("the laptop reads the studio's shell", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;

    net.cut(laptop.key, studio.key);
    quiet(&there).await;
    let p = there.passes.load(SeqCst);
    studio.store.lock().unwrap().set_status(t, "done").unwrap();
    // A step is a boundary: the studio reads its shell again.
    (live.keep_member_event(t, "run-1", "mate:ada", &step())).unwrap();
    until("control: the studio's channel takes the change", || {
        there.passes.load(SeqCst) > p
    })
    .await;
    let idle = passes_in_a_second(&there).await;
    assert!(
        idle <= 1,
        "the studio waits for the laptop's link: {idle} passes"
    );
}

/// The laptop holds a thread of the studio's open while the phone is in the circle too, and the studio leaves the
/// circle: the thread is watched no more, and the laptop's channel waits on nothing for it. Control: the watch was held.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_open_here_whose_computer_left_the_circle_waits_on_nothing() {
    let net = MemNetwork::new();
    let (laptop, studio, phone) = (pc("Laptop", &net), pc("Studio", &net), pc("Phone", &net));
    circle(&[&laptop, &studio, &phone]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let _far = start(&phone);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("control: the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;

    laptop
        .peers
        .with(|m| {
            let me = m.identity().clone();
            let mut c = m.social.circle().unwrap().clone();
            assert!(c.remove(&me, &studio.key, vec![], 3).unwrap());
            assert!(m.social.set_circle(c.entries()));
            Ok(())
        })
        .unwrap();
    until("the laptop holds only the phone's shell", || {
        here.watches.load(SeqCst) == 1
    })
    .await;
    two_passes(&here).await;
    let idle = passes_in_a_second(&here).await;
    assert!(
        idle <= 1,
        "the laptop's channel waits on nothing: {idle} passes"
    );
}

/// The laptop and the studio are linked, in no circle yet; the laptop admits the studio into a circle it founds. The
/// circle comes over the network after the studio's channel made its pass, and the pump's pass that takes it wakes the
/// channel, which watches the laptop's shell at once. Controls: the circle was not taken before that pass; the channel
/// watched nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_circle_that_comes_over_the_network_wakes_the_channel() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    let link = |key, name: &str| seq_peer::social::DeviceLink {
        key,
        name: name.into(),
        since: 1,
        host: false,
        kind: Default::default(),
        expires_at: None,
    };
    for (p, other, name) in [(&laptop, &studio, "Studio"), (&studio, &laptop, "Laptop")] {
        p.peers
            .with_quiet(|m| {
                assert!(m.social.link_device(link(other.key, name)));
                m.go_online()?;
                m.sync_links();
                Ok(())
            })
            .unwrap();
    }
    let there = start(&studio);
    let pump = |p: &Pc| p.peers.with_quiet(|m| m.pump(now_ms())).unwrap();
    until("the two know each other", || {
        pump(&laptop);
        pump(&studio);
        let known = |p: &Pc, o: &Pc| {
            p.peers
                .with_quiet(|m| Ok(m.social.profile_of(&o.key).is_some()))
        };
        known(&laptop, &studio) == Ok(true) && known(&studio, &laptop) == Ok(true)
    })
    .await;
    let admit = link(studio.key, "Studio");
    laptop
        .peers
        .with_quiet(|m| {
            assert!(m.social.admit_device(admit, "Laptop", 2));
            m.pump(now_ms())
        })
        .unwrap();
    quiet(&there).await;
    let circle_here = || studio.peers.with_quiet(|m| Ok(m.circle_keys())).unwrap();
    assert!(circle_here().is_empty(), "control: no circle taken yet");
    assert_eq!(there.watches.load(SeqCst), 0, "control: nothing watched");

    studio.peers.with_pump(|m| m.pump(now_ms())).unwrap();
    assert_eq!(circle_here(), [laptop.key], "the circle came");
    until("the studio's channel watches the laptop's shell", || {
        there.watches.load(SeqCst) == 1
    })
    .await;
}

/// The laptop's network starts again and the studio, running a thread, is not reached on the new one (no link event
/// says it went): the thread reads off, not running. Control: it read running before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computer_not_reached_after_this_computers_network_restarts_reads_off() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("control: the laptop reads the thread as running", || {
        here.live_status(lc).as_deref() == Some("running")
    })
    .await;
    quiet(&here).await;

    // One step, so the laptop's channel hears no link drop on the old network: it is gone with that network.
    (laptop.peers.with(|m| {
        net.cut(laptop.key, studio.key);
        m.set_tap(Arc::default())
    }))
    .unwrap();
    until("the thread reads off", || {
        here.live_status(lc).as_deref() == Some(OFF)
    })
    .await;
}

/// The studio's run ends while the laptop holds its thread open, and the device sync has not brought the run's messages:
/// the laptop holds the end and its channel waits on the device sync, making no pass meanwhile; the sync's rows tell
/// the end. Controls: the end is held (the window has not heard it) until the sync, and heard after.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_runs_end_held_for_its_messages_waits_on_the_device_sync_and_wakes_nothing() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;

    (live.keep_member_event(t, "run-1", "mate:ada", &text("Done."))).unwrap();
    (live.keep_member_event(t, "run-1", "mate:ada", &end())).unwrap();
    until("the laptop shows the run's words", || {
        lw.text(lc) == "Done."
    })
    .await;
    two_passes(&here).await;
    // Counted from a settled schedule, not 100 ms of silence. A CI run saw 2 passes here (cause not found): the
    // message prints both channels' last passes so the next one names it.
    settled(&[("laptop", &here), ("studio", &there)]).await;
    let idle = passes_in_a_second(&here).await;
    assert!(!lw.ended(lc), "control: the end is held for its messages");
    assert!(
        idle <= 1,
        "the laptop waits on the device sync: {idle} passes; {}",
        ledgers(&[("laptop", &here), ("studio", &there)])
    );
    sync(&studio, &laptop);
    until("control: the sync's rows tell the end", || lw.ended(lc)).await;
}

/// A window opens the studio's thread and its ask is lost on the way: the laptop waits for the ask to time out, making
/// no pass meanwhile. Controls: the ask was lost, and the laptop holds the watch asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watch_whose_ask_was_lost_waits_on_its_time_out_and_wakes_nothing() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("the laptop watches the studio's shell", || {
        here.ledger.lock().unwrap().held.len() == 1
            && there.ledger.lock().unwrap().served.len() == 1
    })
    .await;
    quiet(&here).await;

    net.lose(laptop.key, studio.key, seq_peer::env::CHANNEL, 1);
    let _held = here.watch_thread(lc);
    until("control: the ask is lost", || {
        net.losing(laptop.key, studio.key, seq_peer::env::CHANNEL) == 0
    })
    .await;
    two_passes(&here).await;
    assert_eq!(
        here.ledger.lock().unwrap().held.len(),
        2,
        "control: the laptop holds the watch asked"
    );
    let idle = passes_in_a_second(&here).await;
    assert!(
        idle <= 1,
        "the laptop waits for the ask's time out: {idle} passes"
    );
}

/// The laptop's network starts again while its link to the studio is down, and the push the studio makes on the
/// laptop's old thread watch as the link comes back is lost, and so are the laptop's stops of its old watches: the
/// laptop sends each stop again until the studio answers it, so the studio serves exactly the laptop's new ones.
/// Controls: the studio served the old watch, and its push and the laptop's first stops as the link came back were
/// lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computer_whose_network_starts_again_stops_the_watches_of_its_old_network() {
    network_starts_again(false).await;
}

/// The same, with the studio too busy to read anything for longer than PROBE_MS after the link came back: the laptop
/// hears nothing of the watches it asked, lets them go and asks again, and the studio, reading each ask with its stop,
/// serves exactly the ones asked last. Control: the laptop asked again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_computer_whose_network_starts_again_and_asks_again_stops_the_watches_of_its_old_network()
{
    network_starts_again(true).await;
}

async fn network_starts_again(slow_studio: bool) {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("control: the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let old = here.ledger.lock().unwrap().held.clone();

    net.cut(laptop.key, studio.key);
    restart(&laptop);
    two_passes(&here).await;
    net.lose_data(studio.key, laptop.key, seq_peer::env::CHANNEL, 1);
    // The laptop's first frames as the link comes back: the end of the studio's watch its old network served, then its
    // stops.
    net.lose_data(
        laptop.key,
        studio.key,
        seq_peer::env::CHANNEL,
        1 + old.len(),
    );
    let (locked, go) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
    let busy = slow_studio.then(|| {
        let peers = studio.peers.clone();
        std::thread::spawn(move || {
            (peers.with_quiet(|_| {
                locked.0.send(()).unwrap();
                go.1.recv().ok();
                Ok(())
            }))
            .unwrap()
        })
    });
    if busy.is_some() {
        locked.1.recv().unwrap();
        quiet(&there).await;
    }
    assert!(net.mend(laptop.key, studio.key));
    if let Some(busy) = busy {
        let asked = || here.ledger.lock().unwrap().held.clone();
        until("the laptop asks for new watches on the studio", || {
            let a = asked();
            a.len() == 2 && a.is_disjoint(&old)
        })
        .await;
        let first = asked();
        until_within(
            "control: the laptop heard nothing of them and asked again",
            Duration::from_millis(2 * PROBE_MS as u64),
            || {
                let a = asked();
                a.len() == 2 && a.is_disjoint(&old) && a.is_disjoint(&first)
            },
        )
        .await;
        go.0.send(()).unwrap();
        busy.join().unwrap();
    }
    until(
        "control: the studio's push as the link came back is lost",
        || net.losing_data(studio.key, laptop.key, seq_peer::env::CHANNEL) == 0,
    )
    .await;
    until(
        "control: the laptop's first stops as the link came back are lost",
        || net.losing_data(laptop.key, studio.key, seq_peer::env::CHANNEL) == 0,
    )
    .await;
    // The laptop asks again for a watch it heard nothing of PROBE_MS after the link came back, so what it holds is
    // read again on every look, never kept from an earlier one.
    let both = || {
        let (h, s) = (
            here.ledger.lock().unwrap().clone(),
            there.ledger.lock().unwrap().clone(),
        );
        let served: BTreeSet<(KeyId, u64)> = (s.served.iter())
            .filter(|(k, _)| *k == laptop.key)
            .map(|(_, id)| (studio.key, *id))
            .collect();
        let settled = h.held.len() == 2 && h.held.is_disjoint(&old) && served == h.held;
        (settled, h, s)
    };
    let waited = tokio::time::timeout(WAIT, async {
        while !both().0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    if waited.await.is_err() {
        let (_, h, s) = both();
        panic!(
            "timed out: the studio serves exactly the laptop's new watches: it serves {:?}, the laptop holds {:?} \
             (old {old:?}); the studio's last passes {:?}; the laptop's {:?}",
            s.served, h.held, s.passes, h.passes
        );
    }
}

/// The laptop's link to the studio drops (not cut: the next frame dials it again) and a window opens the studio's
/// thread: the watch's ask brings the link back, and the laptop hears the link come back after it asked, while the
/// studio, busy, reads the ask and whatever the laptop sent on the link's return together. The watch is answered and
/// kept: the return sends nothing for a watch still asked (the studio would end a watch it has not started yet), and
/// the answer is the sign of life the return waits for. Controls: the studio read nothing till the laptop had asked
/// and heard the link come back, and served the watch after.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watch_asked_as_its_link_comes_back_is_answered_and_kept() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("the laptop watches the studio's shell", || {
        here.ledger.lock().unwrap().held.len() == 1
            && there.ledger.lock().unwrap().served.len() == 1
    })
    .await;
    quiet(&here).await;
    quiet(&there).await;

    net.drop_link(laptop.key, studio.key);
    two_passes(&here).await;
    two_passes(&there).await;
    // The studio is busy: its channel waits on its machine till the laptop has asked and heard the link come back.
    let (locked, go) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
    let peers = studio.peers.clone();
    let busy = std::thread::spawn(move || {
        (peers.with_quiet(|_| {
            locked.0.send(()).unwrap();
            go.1.recv().ok();
            Ok(())
        }))
        .unwrap()
    });
    locked.1.recv().unwrap();
    // A pass begun before the machine was taken (`two_passes` woke it) may still be ending: no pass begins now, so the
    // channel goes quiet once that one has.
    quiet(&there).await;
    let p = there.passes.load(SeqCst);
    let _held = here.watch_thread(lc);
    two_passes(&here).await;
    two_passes(&here).await;
    assert_eq!(
        there.passes.load(SeqCst),
        p,
        "control: the studio read nothing meanwhile"
    );
    go.0.send(()).unwrap();
    busy.join().unwrap();
    until(
        "control: the studio serves the laptop's thread watch",
        || there.watched.load(SeqCst) >= 1,
    )
    .await;
    two_passes(&there).await;
    two_passes(&here).await;
    let held = here.ledger.lock().unwrap().held.clone();
    // wait: a watch with no sign of life is let go PROBE_MS after its link came back, so that long has to pass.
    tokio::time::sleep(Duration::from_millis(3_300)).await;
    two_passes(&here).await;
    two_passes(&there).await;
    assert_eq!(
        here.ledger.lock().unwrap().held,
        held,
        "the watch is kept, not let go and asked again"
    );
    let served: BTreeSet<(KeyId, u64)> = (there.ledger.lock().unwrap().served.iter())
        .filter(|(k, _)| *k == laptop.key)
        .map(|(_, id)| (studio.key, *id))
        .collect();
    assert_eq!(served, held, "the studio serves what the laptop holds");
}

/// The laptop holds the studio's thread open while its link to the studio is down, so the watch could not be asked; the
/// link comes back and the first frames the laptop sends on it are lost, the thread's ask among them: the ask is let go
/// and asked again PROBE_MS after the link came back, as a watch held then is, not after the ask's time out. Control:
/// the frames were lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watch_asked_as_its_link_comes_back_and_lost_is_asked_again_soon() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lc = copy_of(&laptop, &uid);
    until("the laptop watches the studio's shell", || {
        here.ledger.lock().unwrap().held.len() == 1
            && there.ledger.lock().unwrap().served.len() == 1
    })
    .await;

    net.cut(laptop.key, studio.key);
    let _held = here.watch_thread(lc);
    two_passes(&here).await;
    net.lose(laptop.key, studio.key, seq_peer::env::CHANNEL, 2);
    let back = Instant::now();
    assert!(net.mend(laptop.key, studio.key));
    until("control: the laptop's first frames are lost", || {
        net.losing(laptop.key, studio.key, seq_peer::env::CHANNEL) == 0
    })
    .await;
    until("the studio serves the laptop's thread watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let took = back.elapsed().as_millis();
    assert!(
        took < 2 * PROBE_MS as u128,
        "the ask came again {took} ms after the link came back"
    );
}

/// The studio's pushes on the laptop's watches are answered `Offline` with the link still up and no link event after
/// them (the shipped transport, a frame on a connection that just closed while another one lives): they are tried
/// again, so the window shows the run's words within a few seconds. Control: the studio's pushes were refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_push_answered_offline_with_its_link_up_is_tried_again() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let there = start(&studio);
    let live = engine(&studio, &there, t);
    let here = start(&laptop);
    let lw = window_of(&here);
    let lc = copy_of(&laptop, &uid);
    let _held = here.watch_thread(lc);
    until("control: the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    quiet(&there).await;
    quiet(&here).await;

    let chan = seq_peer::env::CHANNEL;
    net.refuse(studio.key, laptop.key, chan, 2);
    let (tx, rx) = mpsc::channel(32);
    let run = live.pump(t, "claude".into(), rx, |_| true, |_| {});
    tx.send(text("Reading ")).await.unwrap();
    until("control: the studio's pushes were answered Offline", || {
        net.refusing(studio.key, laptop.key, chan) == 0
    })
    .await;
    let refused = Instant::now();
    until("the window shows the run's words", || {
        lw.text(lc) == "Reading "
    })
    .await;
    let took = refused.elapsed().as_millis();
    assert!(took < 3_000, "the words came {took} ms after the refusal");
    tx.send(end()).await.unwrap();
    drop(tx);
    run.await.unwrap().unwrap();
}

/// The first handshake each way on the env channel is lost and neither computer has anything else to send: the
/// laptop's question waits on the studio, heard nothing from since its link came up, so the channel looks again and the
/// handshake goes again; the question is answered in about a second, not at its time out. Control: both handshakes
/// were lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_whose_first_handshake_was_lost_is_answered_in_about_a_second() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let chan = seq_peer::env::CHANNEL;
    net.lose(laptop.key, studio.key, chan, 1);
    net.lose(studio.key, laptop.key, chan, 1);
    let _there = start(&studio);
    let here = start(&laptop);
    until("control: both first handshakes are lost", || {
        net.losing(laptop.key, studio.key, chan) + net.losing(studio.key, laptop.key, chan) == 0
    })
    .await;
    let asked = Instant::now();
    let answer = here.call(studio.key, "env_describe", json!({}), WAIT);
    let took = asked.elapsed().as_millis();
    assert!(answer.is_ok(), "the question is answered: {answer:?}");
    assert!(took < 3_000, "the answer came {took} ms after the question");
}

/// As [`a_question_whose_first_handshake_was_lost_is_answered_in_about_a_second`], for a watch being started: a window
/// opens on the studio's thread, and the studio serves its watch in about a second. Control: both handshakes were lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_watch_whose_first_handshake_was_lost_is_served_in_about_a_second() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let chan = seq_peer::env::CHANNEL;
    net.lose(laptop.key, studio.key, chan, 1);
    net.lose(studio.key, laptop.key, chan, 1);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    until("control: both first handshakes are lost", || {
        net.losing(laptop.key, studio.key, chan) + net.losing(studio.key, laptop.key, chan) == 0
    })
    .await;
    let asked = Instant::now();
    let _held = here.watch_thread(copy_of(&laptop, &uid));
    until("the studio serves the laptop's watch", || {
        there.watched.load(SeqCst) == 1
    })
    .await;
    let took = asked.elapsed().as_millis();
    assert!(
        took < 3_000,
        "the watch was served {took} ms after it was asked"
    );
}

// Generated sequences: what holds whenever nothing is happening.

/// A fixed random source (splitmix64): one seed, one sequence.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % n
    }
}

/// The computers of a generated sequence, by index.
const NAMES: [&str; 3] = ["laptop", "studio", "phone"];
/// The threads, each by the computer that runs it and the mark each of its words starts with.
const RUNS_ON: [(usize, &str); 2] = [(1, "S"), (2, "P")];
/// The windows: the computer each is on and the thread it shows.
const SLOTS: [(usize, usize); 4] = [(0, 0), (0, 1), (1, 1), (2, 0)];
const PAIRS: [(usize, usize); 3] = [(0, 1), (0, 2), (1, 2)];

/// One generated sequence's computers: the laptop only watches; the studio and the phone each run a thread and watch
/// the other's; the laptop (which founded the circle) may remove the phone, the studio taking the new circle too.
struct World {
    net: MemNetwork,
    pcs: Vec<Pc>,
    envs: Vec<EnvHandle>,
    windows: Vec<Arc<Window>>,
    lives: Vec<Arc<Live>>,
    threads: [i64; 2],
    /// Each window's copy of its thread, and its hold while open.
    copies: [i64; 4],
    holds: Vec<Option<ThreadWatch>>,
    runs: [u32; 2],
    words: u32,
    cut: BTreeSet<(usize, usize)>,
    left: bool,
    /// When a link last dropped or came back.
    moved: Instant,
}

impl World {
    /// `iroh`: a frame for a computer cut off is taken and lost, as the shipped transport takes it and dials.
    fn new(iroh: bool) -> World {
        let net = MemNetwork::new();
        net.takes_cut(iroh);
        let pcs = vec![pc("Laptop", &net), pc("Studio", &net), pc("Phone", &net)];
        circle(&[&pcs[0], &pcs[1], &pcs[2]]);
        let made = RUNS_ON.map(|(at, _)| thread_on(&pcs[at]));
        for (a, b) in [(1, 0), (2, 0), (2, 1), (1, 2)] {
            sync(&pcs[a], &pcs[b]);
        }
        let envs: Vec<EnvHandle> = pcs.iter().map(start).collect();
        let windows: Vec<Arc<Window>> = (0..3).map(|_| Arc::default()).collect();
        let lives: Vec<Arc<Live>> = (RUNS_ON.iter().zip(&made))
            .map(|(&(at, _), (t, _))| runs_on(&pcs[at], *t))
            .collect();
        for (i, env) in envs.iter().enumerate() {
            let taps = (RUNS_ON.iter().position(|r| r.0 == i))
                .map_or_else(Arc::default, |k| lives[k].taps.clone());
            env.attach(Side {
                taps,
                events: windows[i].clone(),
                waiting: Box::new(Vec::new),
            });
        }
        let copies = SLOTS.map(|(at, k)| copy_of(&pcs[at], &made[k].1));
        World {
            net,
            pcs,
            envs,
            windows,
            lives,
            threads: [made[0].0, made[1].0],
            copies,
            holds: (0..SLOTS.len()).map(|_| None).collect(),
            runs: [0; 2],
            words: 0,
            cut: BTreeSet::new(),
            left: false,
            moved: Instant::now(),
        }
    }

    fn key(&self, i: usize) -> KeyId {
        self.pcs[i].key
    }

    /// The device sync along each link that is up, between members: each computer takes the others' rows, and its
    /// channel hears that rows came.
    fn device_sync(&self) {
        for (a, b) in [(1, 0), (2, 0), (2, 1), (1, 2)] {
            let pair = (a.min(b), a.max(b));
            if self.cut.contains(&pair) || (self.left && (a == 2 || b == 2)) {
                continue;
            }
            sync(&self.pcs[a], &self.pcs[b]);
        }
    }

    /// One generated event, done; what it was.
    fn act(&mut self, rng: &mut Rng) -> String {
        let r = rng.below(20);
        if matches!(r, 6..=10 | 18) {
            self.moved = Instant::now();
        }
        match r {
            0..=5 => {
                let i = rng.below(SLOTS.len() as u64) as usize;
                let (at, k) = SLOTS[i];
                match self.holds[i].take() {
                    Some(h) => {
                        drop(h);
                        format!(
                            "the {} closes the {}'s thread",
                            NAMES[at], NAMES[RUNS_ON[k].0]
                        )
                    }
                    None => {
                        self.holds[i] = Some(self.envs[at].watch_thread(self.copies[i]));
                        format!(
                            "the {} opens the {}'s thread",
                            NAMES[at], NAMES[RUNS_ON[k].0]
                        )
                    }
                }
            }
            6 | 7 => {
                let (a, b) = PAIRS[rng.below(3) as usize];
                if !self.cut.insert((a, b)) {
                    return self.mend(rng, (a, b));
                }
                self.net.cut(self.key(a), self.key(b));
                format!("the {}-{} link drops", NAMES[a], NAMES[b])
            }
            8 | 9 => match self.cut.iter().next().copied() {
                Some(pair) => self.mend(rng, pair),
                None => self.device_sync_said(),
            },
            10 => {
                let p = rng.below(3) as usize;
                let up: Vec<(usize, usize)> = (PAIRS.iter().copied())
                    .filter(|&(a, b)| (a == p || b == p) && !self.cut.contains(&(a, b)))
                    .collect();
                for &(a, b) in &up {
                    self.net.cut(self.key(a), self.key(b));
                }
                restart(&self.pcs[p]);
                for &(a, b) in &up {
                    self.net.mend(self.key(a), self.key(b));
                }
                format!("the {}'s network starts again", NAMES[p])
            }
            11..=17 => {
                let k = rng.below(2) as usize;
                let run = format!("run-{}", self.runs[k]);
                let (ev, what) = match rng.below(6) {
                    0 => {
                        self.runs[k] += 1;
                        (end(), "ends".to_string())
                    }
                    1 => (step(), "takes a step".to_string()),
                    _ => {
                        self.words += 1;
                        let w = format!("{}{} ", RUNS_ON[k].1, self.words);
                        (text(&w), format!("says {w:?}"))
                    }
                };
                (self.lives[k].keep_member_event(self.threads[k], &run, "mate:ada", &ev)).unwrap();
                format!("the {}'s {run} {what}", NAMES[RUNS_ON[k].0])
            }
            18 if !self.left => {
                self.left = true;
                let phone = self.key(2);
                let entries = (self.pcs[0].peers.with(|m| {
                    let me = m.identity().clone();
                    let mut c = m.social.circle().unwrap().clone();
                    assert!(c.remove(&me, &phone, vec![], 3).unwrap());
                    assert!(m.social.set_circle(c.entries()));
                    m.sync_links();
                    Ok(c.entries().to_vec())
                }))
                .unwrap();
                (self.pcs[1].peers.with(|m| {
                    assert!(m.social.set_circle(&entries));
                    m.sync_links();
                    Ok(())
                }))
                .unwrap();
                "the phone leaves the circle".into()
            }
            _ => self.device_sync_said(),
        }
    }

    fn device_sync_said(&self) -> String {
        self.device_sync();
        "the device sync runs".into()
    }

    /// The link `pair` comes back, at times losing its first frames one way.
    fn mend(&mut self, rng: &mut Rng, (a, b): (usize, usize)) -> String {
        self.cut.remove(&(a, b));
        let lost = match rng.below(3) {
            0 => {
                let (from, to) = if rng.below(2) == 0 { (a, b) } else { (b, a) };
                let n = 1 + rng.below(2) as usize;
                self.net
                    .lose(self.key(from), self.key(to), seq_peer::env::CHANNEL, n);
                format!(
                    ", losing the {}'s first {n} frames to the {}",
                    NAMES[from], NAMES[to]
                )
            }
            _ => String::new(),
        };
        self.net.mend(self.key(a), self.key(b));
        format!("the {}-{} link comes back{lost}", NAMES[a], NAMES[b])
    }

    /// Frames a link was to lose as it came back and did not: a link that holds loses nothing.
    fn lose_no_more(&self) {
        for a in 0..3 {
            for b in (0..3).filter(|&b| b != a) {
                self.net
                    .lose(self.key(a), self.key(b), seq_peer::env::CHANNEL, 0);
            }
        }
    }

    /// The computers watched serve exactly the watches their watchers hold, between members; members serve nothing to,
    /// and hold nothing on, a computer that left.
    fn served_as_held(&self) -> Result<(), String> {
        let ledgers: Vec<Ledger> = (self.envs.iter())
            .map(|e| e.ledger.lock().unwrap().clone())
            .collect();
        let members = self.members();
        for &a in members {
            for &b in members.iter().filter(|&&b| b != a) {
                let ids = |s: &BTreeSet<(KeyId, u64)>, k: KeyId| -> BTreeSet<u64> {
                    s.iter()
                        .filter(|(x, _)| *x == k)
                        .map(|(_, id)| *id)
                        .collect()
                };
                let held = ids(&ledgers[a].held, self.key(b));
                let served = ids(&ledgers[b].served, self.key(a));
                if held != served {
                    let last = |i: usize| Vec::from(ledgers[i].passes.clone()).join("\n    ");
                    return Err(format!(
                        "the {} holds watches {held:?} on the {}, which serves it {served:?}; their last \
                         passes:\n    {}\n  and\n    {}",
                        NAMES[a],
                        NAMES[b],
                        last(a),
                        last(b)
                    ));
                }
            }
        }
        if self.left {
            let phone = self.key(2);
            for &a in members {
                let l = &ledgers[a];
                if l.held.iter().chain(&l.served).any(|(k, _)| *k == phone) {
                    return Err(format!(
                        "the {} still watches with the phone that left: {:?}",
                        NAMES[a], l
                    ));
                }
            }
        }
        Ok(())
    }

    /// Each window shows runs of its own thread only: each word it heard carries its thread's mark.
    fn own_runs_only(&self) -> Result<(), String> {
        for (i, &(at, k)) in SLOTS.iter().enumerate() {
            let mark = RUNS_ON[k].1;
            for (_, e) in self.windows[at].of(self.copies[i]) {
                if let AgentEvent::Text { delta, .. } = e {
                    if !delta.starts_with(mark) {
                        return Err(format!(
                            "the {}'s window on the {}'s thread shows {delta:?}",
                            NAMES[at], NAMES[RUNS_ON[k].0]
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// The computers of the circle now (a computer that left is not counted: what it does no longer reaches them).
    fn members(&self) -> &'static [usize] {
        if self.left {
            &[0, 1]
        } else {
            &[0, 1, 2]
        }
    }

    /// Each computer's channel makes at most one pass in a second, once nothing is happening: no event for a while, and
    /// no watch waiting on a sign of life since its link came back. A second with more than one pass is counted again
    /// and the fewer kept: a timer that comes round every few seconds (every channel's tick, and the frames the others
    /// send on it, a few ms apart) may land two passes in one second, a channel that spins fills both. Counted on a
    /// thread of its own ([`idle_seconds`]).
    async fn idle(&self) -> Result<(), String> {
        let probed = self.moved + Duration::from_millis(PROBE_MS as u64 + 200);
        // wait: a watch whose link came back is let go PROBE_MS after if nothing of it was heard, and asked again.
        tokio::time::sleep(probed.saturating_duration_since(Instant::now())).await;
        let passes: Vec<Arc<AtomicU64>> = self.envs.iter().map(|e| e.passes.clone()).collect();
        let members = self.members();
        let fewest = tokio::task::spawn_blocking(move || idle_seconds(&passes, members))
            .await
            .unwrap()?;
        match members.iter().find(|&&i| fewest[i] > 1) {
            Some(&i) => {
                let l = self.envs[i].ledger.lock().unwrap().clone();
                Err(format!(
                    "the {}'s channel made {} passes in each of two seconds; its last:\n    {}",
                    NAMES[i],
                    fewest[i],
                    Vec::from(l.passes).join("\n    ")
                ))
            }
            None => Ok(()),
        }
    }
}

/// What [`World::idle`] counts, on a thread of its own so that a second is a second: the runtime's timers fire late
/// while its workers are held (the other sequences' syncs and starts on a slow runner), and a "second" that ran five
/// held a tick of every channel each time. Once no channel made a pass for 250 ms (at most 3 s), the passes of each in
/// a second, and in the next if any member made more than one; the fewer of the two kept, for each. A second that ran
/// past 1.2 s (this thread woke late) is no second: the count starts again, and fails if that happens 5 times.
fn idle_seconds(passes: &[Arc<AtomicU64>], members: &[usize]) -> Result<Vec<u64>, String> {
    let read = || -> Vec<u64> { passes.iter().map(|p| p.load(SeqCst)).collect() };
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        let before = read();
        // wait: a channel's quiet is a stretch of real time with no pass in it.
        std::thread::sleep(Duration::from_millis(250));
        if read() == before || Instant::now() > end {
            break;
        }
    }
    let (mut seconds, mut late) = (Vec::<Vec<u64>>::new(), 0);
    let mut mark = (Instant::now(), read());
    while seconds.len() < 2 {
        // wait: what is counted is what the channels do while nothing happens, so a real second has to pass.
        std::thread::sleep(Duration::from_secs(1));
        let now = (Instant::now(), read());
        let made: Vec<u64> = (now.1.iter().zip(&mark.1)).map(|(b, a)| b - a).collect();
        if now.0 - mark.0 > Duration::from_millis(1_200) {
            late += 1;
            if late == 5 {
                return Err(format!(
                    "the count woke late {late} times: no second was counted"
                ));
            }
            seconds.clear();
        } else {
            let calm = members.iter().all(|&i| made[i] <= 1);
            seconds.push(made);
            if calm {
                break;
            }
        }
        mark = now;
    }
    Ok((0..passes.len())
        .map(|i| seconds.iter().map(|s| s[i]).min().unwrap_or(0))
        .collect())
}

impl std::fmt::Debug for Ledger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let short = |s: &BTreeSet<(KeyId, u64)>| -> Vec<String> {
            s.iter()
                .map(|(k, id)| format!("{}:{id}", &k.to_hex()[..6]))
                .collect()
        };
        write!(
            f,
            "served {:?} held {:?}",
            short(&self.served),
            short(&self.held)
        )
    }
}

/// One generated sequence: its events with short gaps, then what must hold with the links as they are, then with every
/// link back. The sequence, if a check fails.
async fn sequence(seed: u64, iroh: bool) -> Result<(), String> {
    let mut rng = Rng(seed);
    let mut w = World::new(iroh);
    let mut said = vec![];
    let net = if iroh {
        ", a frame to a computer cut off taken and lost"
    } else {
        ""
    };
    let fail = |said: &[String], why: String| {
        Err(format!(
            "seed {seed}{net}: {why}\n  after: {}",
            said.join("\n         ")
        ))
    };
    for _ in 0..16 {
        said.push(w.act(&mut rng));
        let gap = rng.below(120);
        // wait: what the computers do between two events is part of the sequence (each gap under 120 ms).
        tokio::time::sleep(Duration::from_millis(gap)).await;
        w.lose_no_more();
    }
    if let Err(why) = w.idle().await {
        return fail(&said, format!("with the links as they are, {why}"));
    }
    if let Err(why) = w.own_runs_only() {
        return fail(&said, why);
    }
    for (a, b) in std::mem::take(&mut w.cut) {
        w.net.mend(w.key(a), w.key(b));
    }
    w.moved = Instant::now();
    w.device_sync();
    said.push("every link comes back, the device sync runs".into());
    if let Err(why) = w.idle().await {
        return fail(&said, format!("with every link back, {why}"));
    }
    let end = Instant::now() + Duration::from_secs(20);
    while let Err(why) = w.served_as_held() {
        if Instant::now() > end {
            return fail(&said, why);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    w.own_runs_only().or_else(|why| fail(&said, why))
}

/// Seeds the generated sequences run, each a different mix of windows opening and closing, links dropping and coming
/// back (some losing their first frames), networks starting again, runs' events, the device sync and the phone
/// leaving the circle.
const SEEDS: [u64; 32] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32,
];

/// Whatever happened before, whenever nothing is happening: the computer watched serves exactly the watches its
/// watcher holds (once every link is back), no channel makes more than one pass in a second (with the links as the
/// sequence left them, and with every link back), and a window shows runs of its own thread only. Over generated
/// sequences, one per seed: an even seed's network refuses a frame for a computer cut off, as the in-memory network
/// does, an odd seed's takes it and loses it, as the shipped transport does. At most 16 run at once (well under a
/// minute in all). A failure prints its seed and its sequence.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whatever_happened_nothing_is_served_unheld_nothing_spins_and_no_window_shows_another_thread(
) {
    let began = Instant::now();
    let at_once = Arc::new(tokio::sync::Semaphore::new(16));
    let runs: Vec<_> = (SEEDS.iter())
        .map(|&s| {
            let (at_once, iroh) = (at_once.clone(), s % 2 == 1);
            tokio::spawn(async move {
                let _turn = at_once.acquire_owned().await;
                let r = sequence(s, iroh).await;
                eprintln!("seed {s} (iroh {iroh}): {} ms", began.elapsed().as_millis());
                r
            })
        })
        .collect();
    let mut failed = vec![];
    for r in runs {
        if let Err(why) = r.await.unwrap() {
            failed.push(why);
        }
    }
    eprintln!(
        "generated: {} sequences in {} ms",
        SEEDS.len(),
        began.elapsed().as_millis()
    );
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
}

/// The count of a channel that spins, controlled: a quiet circle counts calm, and a channel whose every pass wakes the
/// next, or one woken every 300 ms (three passes a second), fails it, named.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_idle_count_passes_a_quiet_circle_and_catches_a_channel_that_wakes_itself() {
    let w = World::new(false);
    w.idle().await.expect("control: a quiet circle counts calm");
    for every in [None, Some(300)] {
        let stop = Arc::new(AtomicBool::new(false));
        let (env, stopped) = (w.envs[1].clone(), stop.clone());
        let spin = std::thread::spawn(move || {
            while !stopped.load(SeqCst) {
                let p = env.passes.load(SeqCst);
                env.wake.notify();
                match every {
                    // Each pass wakes the next.
                    None => {
                        while env.passes.load(SeqCst) == p && !stopped.load(SeqCst) {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    }
                    // wait: the planted spin's cadence is real time, as a channel's own short timer would be.
                    Some(ms) => std::thread::sleep(Duration::from_millis(ms)),
                }
            }
        });
        let counted = w.idle().await;
        stop.store(true, SeqCst);
        spin.join().unwrap();
        let why = counted.expect_err("the studio's channel spins");
        assert!(
            why.starts_with("the studio's channel made"),
            "{every:?}: {why}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workbench_reads_the_owners_live_status_before_the_next_sync() {
    let net = MemNetwork::new();
    let (laptop, studio) = (pc("Laptop", &net), pc("Studio", &net));
    circle(&[&laptop, &studio]);
    let (t, uid) = thread_on(&studio);
    sync(&studio, &laptop);
    let api = api_of(&laptop);
    let there = start(&studio);
    let _live = engine(&studio, &there, t);
    let here = start(&laptop);
    let _window = window_of(&here);
    let copy = copy_of(&laptop, &uid);
    let working = || {
        api.v2_workbench_snapshot()
            .unwrap()
            .threads
            .iter()
            .any(|r| {
                r.id == copy.to_string() && r.status == crate::v2_bridge::V2ThreadStatus::Working
            })
    };
    until("owner started", || {
        here.live_status(copy).as_deref() == Some("running")
    })
    .await;
    assert!(working(), "a copied thread runs before another store sync");
    net.cut(laptop.key, studio.key);
    until("link dropped", || {
        here.live_status(copy).as_deref() == Some(OFF)
    })
    .await;
    assert!(!working());
}
