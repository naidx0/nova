//! Every window sees the same, whatever happens to it.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_link::{Later, Local, Out, Road, Stream};
use nova_model::*;
use std::{
    io,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};

/// A way that breaks after so many bytes, wherever that is, a few times. Then it holds.
struct Breaks {
    road: Local,
    after: Vec<usize>,
    dials: AtomicUsize,
}

impl Road for Breaks {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let Some(after) = self.after.get(self.dials.fetch_add(1, Ordering::SeqCst)).copied() else {
                return self.road.dial().await;
            };
            let (from, mut to) = tokio::io::split(self.road.dial().await?);
            let (near, far) = tokio::io::duplex(64 << 10);
            let (mut up, mut down) = tokio::io::split(far);
            let mut from = from.take(after as u64);
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::io::copy(&mut from, &mut down) => {}
                    _ = tokio::io::copy(&mut up, &mut to) => {}
                }
                let _ = down.shutdown().await;
            });
            Ok(Box::new(near) as Box<dyn Stream>)
        })
    }
}

fn assert_same(a: &Window, b: &Window, thing: ThingId) {
    assert_eq!(a.things, b.things);
    assert_eq!(a.items[&thing], b.items[&thing]);
}

#[tokio::test]
async fn two_windows_and_one_that_was_away_see_the_same_rows_and_words() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut one = Window::open(folder.path());
    let thing = one.thread().await;
    let mut two = Window::open(folder.path());
    two.look_at(thing).await;
    // Breaks in the middle of whatever comes at these places: a row, an item, a word.
    let after = vec![700, 1_501, 2_222, 5_003, 9_009, 4_444, 7_777, 1_234];
    let breaks = after.len();
    let mut away = Window::by(Breaks { road: Local::of(folder.path()).unwrap(), after, dials: AtomicUsize::new(0) });
    away.send(Up::Open { thing, since: None, last: 100 });

    one.say(thing, "think hmm\nran make\nplan a, b\nsay Grüße!\ntype 800\nmore  end").await;
    let (_, act) = say(thing, "say second answer");
    two.ok(act).await;
    tokio::join!(one.ended(thing, 2), two.ended(thing, 2), async {
        away.until("the session", |w| w.items.contains_key(&thing) && w.things.contains_key(&thing)).await;
        away.ended(thing, 2).await;
    });
    // It asks less often each time, so by now there may be nothing left to break in.
    let end = Instant::now() + LONG_ENOUGH;
    while away.byes < breaks {
        assert!(Instant::now() < end, "it broke {} times", away.byes);
        // Giving it the same name twice sends no news for the line to break in.
        one.ok(Act::Rename { id: thing, name: format!("One, edit {}", one.done.len()) }).await;
        away.wait(20).await;
    }
    for w in [&mut one, &mut two, &mut away] {
        w.ok(Act::Rename { id: thing, name: "One".into() }).await;
        w.until("the name", |w| w.thing(thing).name == "One").await;
    }
    one.wait(100).await;
    two.wait(100).await;
    away.wait(100).await;
    // One that comes only now.
    let mut late = Window::open(folder.path());
    late.look_at(thing).await;
    late.until("the rows", |w| w.things.contains_key(&thing)).await;

    assert!(two.grown > 400 && two.words(thing).iter().any(|t| t.ends_with(" 799 800 end")));
    for other in [&two, &away, &late] {
        assert_same(&one, other, thing);
    }
}

#[tokio::test]
async fn the_same_act_from_two_windows_and_after_a_restart_happens_once() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut one = Window::open(folder.path());
    let thing = one.thread().await;
    let mut two = Window::open(folder.path());
    two.look_at(thing).await;

    let (id, (item, act)) = (ActId::new(), say(thing, "say only once"));
    let (a, b) = tokio::join!(one.act_as(id, act.clone()), two.act_as(id, act.clone()));
    assert_eq!((a, b), (Outcome::Ok, Outcome::Ok));
    // A refusal is an answer too, and stays the same after the reason is gone.
    let (late, stop) = (ActId::new(), Act::Rename { id: ThingId::new(), name: "x".into() });
    let refused = one.act_as(late, stop.clone()).await;
    one.ended(thing, 1).await;

    host.kill_and_start();
    one.until("the host again", |w| w.starts.len() == 2).await;
    assert_eq!(one.act_as(id, act).await, Outcome::Ok);
    assert_eq!(one.act_as(late, stop).await, refused);
    let other = one.act_as(id, Act::Delete { id: thing }).await;
    assert!(matches!(other, Outcome::No(No { code: NoCode::Clash, .. })));
    one.wait(200).await;
    assert_eq!((one.words(thing), one.ends(thing).len()), (vec!["only once"], 1));
    assert_eq!(one.all(thing).filter(|i| i.id == item).count(), 1);
    assert_eq!(times_told(folder.path(), "say only once"), 1);
}

/// A window that never reads, below the client: hello, watch, open, and then nothing.
async fn stuck(folder: &Path, thing: ThingId) -> Box<dyn Stream> {
    let mut stream = Local::of(folder).unwrap().dial().await.unwrap();
    let hello = Up::Hello { protocol: PROTOCOL, window: "stuck".into() };
    for up in [hello, Up::Watch { since: None }, Up::Open { thing, since: None, last: 9 }] {
        let (near, mut far) = tokio::io::duplex(1 << 10);
        let (_ear, line, send) = nova_link::open(Box::new(near));
        line.send(Out::words(&up).unwrap());
        let mut bytes = vec![0; 1 << 10];
        let length = tokio::select! {
            _ = send => unreachable!(),
            length = far.read(&mut bytes) => length.unwrap(),
        };
        stream.write_all(&bytes[..length]).await.unwrap();
    }
    stream
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stuck_window_holds_up_nobody_and_can_catch_up() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut one = Window::open(folder.path());
    let thing = one.thread().await;
    let mut stream = stuck(folder.path(), thing).await;
    // This one has a real link, but takes nothing for a while.
    let mut sleepy = Window::open(folder.path());
    sleepy.look_at(thing).await;

    // A window is let go when more than 8 MB wait for it. This is 12.
    one.say(thing, "flood 12000").await;
    one.ended(thing, 1).await;
    let other = one.thread().await;
    one.say(other, "say quick").await;
    one.ended(other, 1).await;
    // Both answers arrive in full before we read even one byte from the stuck window.
    let words = one.words(thing).concat();
    assert!(words.strip_prefix("Flood:").is_some_and(|text| text == "0123456789".repeat(1_200_000)));
    assert_eq!(one.words(other), ["quick"]);

    // The host let go of the stuck one; what was on its way still ends.
    let gone = tokio::time::timeout(LONG_ENOUGH, tokio::io::copy(&mut stream, &mut tokio::io::sink())).await;
    let bytes = gone.expect("a stuck window was never let go").unwrap_or(0);
    assert!(bytes < 12_000_000, "{bytes}");
    sleepy.ended(thing, 1).await;
    sleepy.until("the other session", |w| w.things.contains_key(&other) && !w.busy(other)).await;
    assert_eq!(sleepy.byes, 1);
    assert_same(&one, &sleepy, thing);
}

#[tokio::test]
async fn a_window_of_another_version_is_told_why() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    Window::open(folder.path()).thread().await;
    let stream = Local::of(folder.path()).unwrap().dial().await.unwrap();
    let (mut ear, line, send) = nova_link::open(stream);
    tokio::spawn(send);
    line.send(Out::words(&Up::Hello { protocol: PROTOCOL + 1, window: "newer".into() }).unwrap());
    let Down::Bye { words } = ear.next().await.unwrap() else { panic!("no goodbye") };
    assert!(words.contains("not the same version"));
    assert!(ear.next::<Down>().await.is_err());
}

#[tokio::test]
async fn a_damaged_file_is_told_and_can_be_decided() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("nova.db"), "not at all what it should be".repeat(300)).unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.until("a decision", |w| w.decisions.len() == 1).await;
    assert!(w.decisions[0].why.contains("nova.db.damaged-"), "{:?}", w.decisions);
    let decision = w.decisions[0].id;
    assert_eq!(
        w.no(Act::Decide { decision, choice: "Mend it".into(), asked: w.decisions[0].made }).await,
        NoCode::Late,
        "it offers no such thing"
    );
    w.ok(w.press(decision, 0)).await;
    assert!(matches!(w.decisions[0].state, Decided::Chosen { choice: 0, .. }));
    assert_eq!(w.no(w.press(decision, 0)).await, NoCode::Late);
    // Only said, and nothing was done because of it: so it can stand here again.
    w.ok(Act::Undo { decision }).await;
    assert_eq!(w.no(Act::Undo { decision }).await, NoCode::Late);
    w.ok(w.press(decision, 0)).await;
    host.kill_and_start();
    let mut later = Window::open(folder.path());
    later.until("the decision", |w| w.decisions.len() == 1).await;
    assert!(matches!(later.decisions[0].state, Decided::Chosen { .. }));
}

#[tokio::test]
async fn a_bad_place_in_the_file_costs_one_thread_and_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let mut threads = vec![];
    for n in 0..6 {
        let thing = w.thread().await;
        for part in 0..4 {
            w.say(thing, &format!("say {n} {part} {}", "words ".repeat(900))).await;
        }
        w.ended(thing, 4).await;
        threads.push(thing);
    }
    drop(w);
    host.kill();
    let file = folder.path().join("nova.db");
    // Everything into the one file, and the page in the middle of a thread's words made worthless.
    drop(nova_store::Store::open(&file).unwrap());
    let mut bytes = std::fs::read(&file).unwrap();
    let at = bytes.windows(8).rposition(|w| w == b"say 2 2 ").expect("the words are there");
    bytes[at / 4096 * 4096..][..4096].fill(0xA5);
    std::fs::write(&file, bytes).unwrap();

    host.kill_and_start();
    let mut w = Window::open(folder.path());
    for thing in &threads {
        w.send(Up::Open { thing: *thing, since: None, last: 100 });
    }
    w.until("an answer for each", |w| w.items.len() + w.not_open.len() == threads.len() && !w.things.is_empty()).await;
    let bad: Vec<ThingId> = w.not_open.iter().map(|(thing, _)| *thing).collect();
    assert_eq!(bad, [threads[2]]);
    assert!(w.not_open[0].1.words.contains("Your other sessions are fine"), "{:?}", w.not_open);
    assert_eq!((w.things.len(), w.decisions.len()), (threads.len() + 1, 0));
    w.say(threads[4], "say still good").await;
    w.ended(threads[4], 5).await;
    assert_eq!(w.starts.len(), 1, "the connection was lost");
}

/// An older copy of the file is put back while a window stays open. It must not go on showing what is not there.
#[tokio::test]
async fn after_an_old_copy_is_put_back_a_window_shows_what_is_there() {
    // The copy is from the start that the window knows, or from two starts before.
    for starts in [0, 2] {
        let folder = tempfile::tempdir().unwrap();
        let mut host = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        let (room, deleted) = (w.make(Kind::Room).await, w.make(Kind::Room).await);
        w.look_at(room).await;
        w.say(room, "before").await;
        let (file, copy) = (folder.path().join("nova.db"), folder.path().join("copy"));
        rusqlite::Connection::open(&file).unwrap().execute("VACUUM INTO ?", [copy.display().to_string()]).unwrap();
        w.say(room, "after").await;
        w.ok(Act::Rename { id: room, name: "Later".into() }).await;
        w.ok(Act::Delete { id: deleted }).await;
        let later = w.make(Kind::Room).await;
        for n in 0..starts {
            host.kill_and_start();
            w.ok(Act::Rename { id: room, name: format!("Later {n}") }).await;
        }
        w.until("all of it", |w| w.things.contains_key(&later) && w.gone.contains(&deleted)).await;
        host.kill();
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", file.display()));
        }
        std::fs::rename(&copy, &file).unwrap();
        host.kill_and_start();
        let mut new = Window::open(folder.path());
        new.look_at(room).await;
        new.until("the list", |w| w.things.len() == 3).await;
        w.until("the host again", |w| w.starts.len() == starts + 2).await;
        w.ok(Act::Seen { id: room }).await;
        w.wait(200).await;
        assert_eq!((&w.things, &w.items[&room]), (&new.things, &new.items[&room]), "{starts} starts later");
        // And what is new reaches it.
        let after = w.say(room, "goes on").await;
        w.until("the new message", |w| w.sent(after).is_some()).await;
    }
}

/// The line breaks between two parts of the list, and before the window is back an older copy lies there. What came in
/// the first part does not mean that everything up to it is known.
#[tokio::test]
async fn a_break_between_two_parts_of_the_list_leaves_nothing_out() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let (workspace, first) = (w.workspace().await, w.make(Kind::Room).await);
    for _ in 0..1_100 {
        w.ok(Act::Make { id: ThingId::new(), workspace, kind: Kind::Room, name: None }).await;
    }
    let (file, copy) = (folder.path().join("nova.db"), folder.path().join("copy"));
    rusqlite::Connection::open(&file).unwrap().execute("VACUUM INTO ?", [copy.display().to_string()]).unwrap();
    // It moves to the end of the list, so it is in the last part.
    w.ok(Act::Rename { id: first, name: "Later".into() }).await;
    let start = w.starts[0];
    let mut raw = Raw::open(folder.path()).await;
    raw.say(&Up::Watch { since: None });
    let Down::Rows { rev, rows, .. } = raw.hear().await else { panic!("not the list") };
    let has = |rows: &[Row], id: ThingId| rows.iter().any(|r| r.id() == Some(id.0));
    assert!(rows.len() < 1_100 && !has(&rows, first), "this shows nothing");
    host.kill();
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", file.display()));
    }
    std::fs::rename(&copy, &file).unwrap();
    host.kill_and_start();
    let mut raw = Raw::open(folder.path()).await;
    raw.say(&Up::Watch { since: Some(Since { start, rev, half: None, tail: None }) });
    let mut all = rows;
    while !has(&all, first) {
        match timeout(Duration::from_secs(3), raw.hear()).await {
            Ok(Down::Rows { rows, .. }) => all.extend(rows),
            other => panic!("the row that moved is missing for good: {other:?}"),
        }
    }
}

/// A list of more than 10 MB, and a talk with long answers in the first session.
fn long_list(folder: &Path) -> ThingId {
    use nova_store::{Keep, Store};
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let workspace = WorkspaceId::new();
    let all: Vec<_> = (0..2_600).map(|_| ThingId::new()).collect();
    store.write(Keep::Soon, |w| w.put_workspace(Workspace::new(workspace, "Work".into(), None, 1))).unwrap();
    for some in all.chunks(100) {
        let put = |w: &mut nova_store::Write| {
            some.iter().try_for_each(|id| {
                let kind = Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
                w.put_thing(Thing { line: "long ".repeat(800), ..Thing::new(*id, workspace, kind, "One".into(), 1) })
            })
        };
        store.write(Keep::Soon, put).unwrap();
    }
    let say = |w: &mut nova_store::Write| {
        let long = || Body::Words { text: "word ".repeat(20_000), done: true };
        (0..20).try_for_each(|_| w.add(all[0], ItemId::new(), None, long()).map(|_| ()))
    };
    store.write(Keep::Soon, say).unwrap();
    all[0]
}

async fn greets(folder: &Path) -> Box<dyn Stream> {
    // The first one that finds the engine there.
    Window::open(folder).until("the engine", |w| !w.things.is_empty()).await;
    Local::of(folder).unwrap().dial().await.unwrap()
}

#[tokio::test]
async fn a_reply_goes_past_a_list_that_is_longer_than_what_may_wait_for_one_window() {
    let folder = tempfile::tempdir().unwrap();
    let thing = long_list(folder.path());
    let _host = Engine::start(folder.path());
    let (mut ear, line, send) = nova_link::open(greets(folder.path()).await);
    tokio::spawn(send);
    let say = |up: Up| line.send(Out::words(&up).unwrap());
    say(Up::Hello { protocol: PROTOCOL, window: "far".into() });
    say(Up::Watch { since: None });
    let (mut rows, mut before) = (0, None);
    while rows < 2_600 {
        match timeout(LONG_ENOUGH, ear.next::<Down>()).await.expect("no word").unwrap() {
            Down::Rows { rows: some, .. } => {
                if rows == 0 {
                    say(Up::Get { id: 7, get: Get::Older { thing, before: 5, count: 1, light: false } });
                }
                rows += some.len();
            }
            Down::Got { id: 7, .. } => before = Some(rows),
            _ => {}
        }
        // A line that takes a moment for each.
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let before = before.unwrap_or(rows);
    assert!(before < 1_300, "the reply came behind {before} of {rows} rows");
}

/// Each word is as long as the room between the two, so a word that went was heard.
#[tokio::test]
async fn who_asks_and_never_reads_is_not_heard_for_ever() {
    let folder = tempfile::tempdir().unwrap();
    let thing = long_list(folder.path());
    let _host = Engine::start(folder.path());
    let old = Up::Get { id: 7, get: Get::Older { thing, before: 20, count: 20, light: false } };
    // The list is 10 MB, and each of those answers 0.5 MB.
    for (asks, most) in [(Up::Watch { since: None }, 12), (old, 45)] {
        let (_from, mut to) = tokio::io::split(greets(folder.path()).await);
        let long = |up: &Up| {
            let mut all = serde_json::to_vec(up).unwrap();
            all.resize(256 << 10, b' ');
            [&(all.len() as u32).to_le_bytes()[..], &all].concat()
        };
        to.write_all(&long(&Up::Hello { protocol: PROTOCOL, window: "deaf".into() })).await.unwrap();
        to.write_all(&long(&Up::Watch { since: None })).await.unwrap();
        let mut heard = 0;
        while heard < 60 && timeout(Duration::from_secs(3), to.write_all(&long(&asks))).await.is_ok_and(|it| it.is_ok())
        {
            heard += 1;
        }
        println!("{heard} times: {asks:?}");
        assert!(heard <= most, "heard {heard} times: {asks:?}");
        // Nobody else waits for it.
        Window::open(folder.path()).until("the list", |w| w.things.len() > 2_600).await;
    }
}
