//! A window that was away for long hears only the newest page of a talk. Here its line breaks at any byte, its engine ends,
//! and while it is away hundreds of items come and old ones become others. The person scrolls and goes elsewhere meanwhile.
//! In the end the talk is that of a window that was never there before, and who read further up never lost the place.
//! `NOVA_ROUNDS` and `NOVA_SEED` choose the rounds, `NOVA_TRACE=1` prints what comes.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)]

use nova_desk::{Desk, Is, Out, RowId, View};
use nova_host::{Limits, Options, Pretend, Within};
use nova_link::{Later, Local, Road, Stream};
use nova_model::*;
use nova_store::{Keep, Store};
use std::{
    collections::{HashSet, VecDeque},
    io,
    path::Path,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    sync::mpsc,
    time::timeout,
};

struct Luck(u64);

impl Luck {
    fn to(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % most
    }
}

/// Each line ends after some bytes to the window, by chance and never after more than `most`. 0: none breaks.
struct Breaks {
    road: Local,
    most: Arc<AtomicUsize>,
    luck: AtomicU64,
}

struct Cut {
    line: Box<dyn Stream>,
    left: usize,
    most: Arc<AtomicUsize>,
}

impl Road for Breaks {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let line = self.road.dial().await?;
            let mut luck = Luck(self.luck.load(Relaxed));
            let left = 1 + luck.to(self.most.load(Relaxed).max(1));
            self.luck.store(luck.0, Relaxed);
            Ok(Box::new(Cut { line, left, most: self.most.clone() }) as Box<dyn Stream>)
        })
    }
}

impl AsyncRead for Cut {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, to: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        if self.most.load(Relaxed) == 0 {
            return Pin::new(&mut self.line).poll_read(cx, to);
        }
        if self.left == 0 {
            return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
        }
        let mut some = [0; 16 << 10];
        let most = some.len().min(self.left).min(to.remaining());
        let mut some = ReadBuf::new(&mut some[..most]);
        let read = Pin::new(&mut self.line).poll_read(cx, &mut some);
        to.put_slice(some.filled());
        self.left -= some.filled().len();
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

struct Window {
    desk: Desk,
    up: mpsc::UnboundedSender<Up>,
    down: mpsc::Receiver<Down>,
    /// How often its line broke, how many answers left a hole, and the most items of one answer.
    seen: [usize; 3],
    end: u64,
    /// Pages that were asked for, their bytes, and those of the largest.
    older: [usize; 3],
    /// These began anew, as when their engine started again before all of an answer was here. Nobody can stay there.
    void: HashSet<ThingId>,
    /// What was asked and what came last, for one that waits in vain.
    last: VecDeque<String>,
    /// How far the list is that it has.
    rev: Rev,
}

/// Ids begin with the time, so those of one round differ only further back.
fn end_of(id: &ThingId) -> String {
    let all = id.to_string();
    all[all.len() - 4..].into()
}

impl Window {
    fn new(road: impl Road, luck: u8) -> Self {
        let mut desk = Desk::open([], 1_750_000_000_000, [luck; 16]);
        desk.link("web");
        let (up, down) = nova_link::connect(road, "storm");
        let (void, last) = (HashSet::new(), VecDeque::new());
        let mut it = Self { desk, up, down, seen: [0; 3], end: 0, older: [0; 3], void, last, rev: 0 };
        it.says();
        it
    }

    fn says(&mut self) {
        for out in self.desk.take() {
            if let Out::Say { up, .. } = out {
                match &up {
                    Up::Get { id, get: Get::Older { thing, before, count, .. } } if !thing.0.is_nil() => {
                        self.notes(format!("asks {id} for {count} before {before} of {}", end_of(thing)))
                    }
                    Up::Open { thing, since, .. } => self.notes(format!("opens {} since {since:?}", end_of(thing))),
                    _ => {}
                }
                self.up.send(up).unwrap();
            }
        }
    }

    fn notes(&mut self, what: String) {
        self.last.push_back(what);
        if self.last.len() > 30 {
            self.last.pop_front();
        }
    }

    fn hears(&mut self, down: Down) {
        match &down {
            Down::Got { id, got: Ok(Got::Older { items, .. }) } if !items.is_empty() => {
                let [first, last] = [items.last(), items.first()].map(|it| it.map_or(0, |it| it.n));
                self.notes(format!("got {id}: {first} to {last}"));
            }
            Down::Got { id, got: Err(why) } => self.notes(format!("got {id}: {why:?}")),
            Down::Items { thing, items, anew, .. } => {
                let [first, last] = [items.first(), items.last()].map(|it| it.map_or(0, |it| it.n));
                self.notes(format!("hears {first} to {last} of {}, anew {anew}", end_of(thing)));
            }
            Down::Rows { rev, rows, anew } => {
                self.rev = *rev;
                let mark = |row: &Row| match row {
                    Row::Thing(it) => Some(format!("{} {:?}", end_of(&it.id), it.mark)),
                    _ => None,
                };
                let marks: Vec<_> = rows.iter().filter_map(mark).collect();
                self.notes(format!("list of {}, anew {anew}: {}", rows.len(), marks.join(", ")));
            }
            Down::Bye { .. } => self.notes("bye".into()),
            Down::Welcome { .. } => self.notes("welcome".into()),
            _ => {}
        }
        if let Down::Got { got: Ok(Got::Older { items, .. }), .. } = &down
            && !items.is_empty()
        {
            let bytes = serde_json::to_vec(&down).unwrap().len();
            self.older = [self.older[0] + 1, self.older[1] + bytes, self.older[2].max(bytes)];
        }
        match &down {
            Down::Bye { .. } => self.seen[0] += 1,
            Down::Items { items, older: Some(_), anew, .. } => {
                let first = items.iter().map(|it| it.n).find(|n| *n > self.end);
                self.seen[1] += usize::from(!anew && self.end > 0 && first.is_some_and(|n| n > self.end + 1));
                self.seen[2] = self.seen[2].max(items.len());
            }
            _ => {}
        }
        if std::env::var_os("NOVA_TRACE").is_some() {
            match &down {
                Down::Items { thing, items, anew, older, rev } => {
                    let all = (items.first().map(|it| it.n), items.last().map(|it| it.n), items.len());
                    println!("{} {all:?} anew {anew} older {older:?} rev {rev}", end_of(thing));
                }
                Down::Got { got: Ok(Got::Older { items, .. }), .. } => {
                    println!("page {:?} {:?}", items.last().map(|it| it.n), items.first().map(|it| it.n))
                }
                Down::Bye { .. } | Down::Welcome { .. } => {
                    println!("{}", if matches!(down, Down::Bye { .. }) { "bye" } else { "welcome" })
                }
                _ => {}
            }
        }
        if let Down::Items { thing, items, anew, .. } = &down {
            if *anew {
                self.void.insert(*thing);
            }
            self.end = items.iter().map(|it| it.n).fold(if *anew { 0 } else { self.end }, u64::max);
        }
        self.desk.hear("web", down);
        self.says();
    }

    /// Hears until nothing comes for so long.
    async fn rests(&mut self, ms: u64) {
        while let Ok(Some(down)) = timeout(Duration::from_millis(ms), self.down.recv()).await {
            self.hears(down);
        }
    }

    /// Each session as this window has it.
    fn has(&self) -> String {
        let one = |it: &nova_model::Thing| {
            format!("\n  {} {:?}, at it {:?}, rev {}", end_of(&it.id), it.mark, it.at_it, it.rev)
        };
        format!("a list up to rev {}{}", self.rev, self.desk.things().map(one).collect::<String>())
    }

    async fn until(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
        self.until_as(what, is, None).await;
    }

    /// One that waits in vain says what it has, and what the other one has.
    async fn until_as(&mut self, what: &str, is: impl Fn(&Self) -> bool, other: Option<&Self>) {
        let wait = async {
            while !is(self) {
                let down = self.down.recv().await.unwrap();
                self.hears(down);
            }
        };
        if timeout(Duration::from_secs(30), wait).await.is_err() {
            let last = self.last.iter().map(|it| format!("\n  {it}")).collect::<String>();
            let other = other.map(|it| format!("\nThe other window has {}", it.has())).unwrap_or_default();
            let has = self.has();
            panic!("still waiting for {what}. What was asked and what came last:{last}\nIt has {has}{other}");
        }
    }

    fn rows(&self, thing: ThingId) -> Vec<RowId> {
        self.desk.row_ids(thing).map(|it| it.0).collect()
    }

    /// All of the talk, from its very first item, with all that is folded open.
    async fn whole(&mut self, thing: ThingId) -> Vec<String> {
        self.desk.go(View::Thing(thing));
        self.says();
        // On a busy machine a page can take longer than any silence that one would wait for.
        self.until("all of it up to its end", |w| w.desk.is_all_here(thing)).await;
        self.rests(150).await;
        while self.desk.around(thing).older {
            let had = self.rows(thing).len();
            self.notes(format!("shows {had} rows of {}", end_of(&thing)));
            self.desk.scrolled_up(thing);
            self.says();
            self.until("what is before it", |w| w.rows(thing).len() != had || !w.desk.around(thing).older).await;
        }
        self.desk.stand(thing, u64::MAX);
        let closed = |d: &Desk| d.talk(thing).find(|r| matches!(r.is, Is::Fold { open: false, .. })).map(|r| r.id);
        while let Some(fold) = closed(&self.desk) {
            self.desk.unfold(thing, fold);
        }
        self.desk.talk(thing).map(|r| format!("{:?} {:?}", r.id, r.is)).collect()
    }
}

fn start(folder: &Path) -> Within {
    Within::new(
        Options {
            folder: folder.into(),
            name: "Here".into(),
            limits: Limits::default(),
            agents: vec![Arc::new(Pretend { log: folder.join("turns") })],
            tools: None,
            outside: vec![],
            keys: None,
        },
        None,
    )
}

fn words(luck: &mut Luck, n: usize) -> Body {
    let long = [1, 1, 10, 60, 3_000][luck.to(5)];
    Body::Words { text: format!("{n} {}", "word ".repeat(long + luck.to(40))), done: true }
}

fn any(luck: &mut Luck, n: usize) -> Body {
    match luck.to(12) {
        0 => Body::Said(Said {
            by: Who::Me,
            text: format!("Said {n}"),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
        1 => Body::Note(format!("Note {n}")),
        _ => words(luck, n),
    }
}

/// While the engine is not there: so many more, and some of those that were there are others now.
fn goes_on(folder: &Path, things: &[ThingId], luck: &mut Luck, more: usize) {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    for thing in things {
        // Each moment by itself, so that a part of an answer can end between two of them.
        for piece in 0..1 + luck.to(4) {
            let old: Vec<_> = store.older(*thing, u64::MAX >> 32, 100_000).unwrap();
            let add = |w: &mut nova_store::Write| {
                for _ in 0..luck.to(6) {
                    let Some(it) = old.get(luck.to(old.len().max(1))) else { break };
                    if matches!(it.body, Body::Words { .. }) {
                        let n = 1_000_000 + luck.to(1_000_000);
                        w.put_item(Item { body: words(luck, n), ..it.clone() })?;
                    }
                }
                for n in 0..more / 4 * (piece + 1) / 2 {
                    w.add(*thing, ItemId::new(), None, any(luck, old.len() + n))?;
                }
                Ok(())
            };
            store.write(Keep::Soon, add).unwrap();
        }
    }
}

async fn round(seed: u64) -> [usize; 4] {
    let folder = tempfile::tempdir().unwrap();
    let mut luck = Luck(seed);
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let space = WorkspaceId::new();
    let things = [ThingId::new(), ThingId::new(), ThingId::new()];
    store
        .write(Keep::Soon, |w| {
            w.put_workspace(Workspace::new(space, "Work".into(), None, 1))?;
            for (n, id) in things.iter().enumerate() {
                let kind = Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
                w.put_thing(Thing::new(*id, space, kind, format!("Session {n}"), 1))?;
            }
            Ok(())
        })
        .unwrap();
    drop(store);
    let first = luck.to(400);
    goes_on(folder.path(), &things, &mut luck, first);
    let mut engine = Some(start(folder.path()));
    let most = Arc::new(AtomicUsize::new(0));
    let road = Breaks { road: Local::of(folder.path()).unwrap(), most: most.clone(), luck: AtomicU64::new(seed ^ 77) };
    let mut w = Window::new(road, 1);
    let mut other = Window::new(Local::of(folder.path()).unwrap(), 2);
    let talk = things[0];
    w.until("the list", |w| w.desk.thing(talk).is_some()).await;
    w.desk.go(View::Thing(talk));
    w.says();
    w.until("the talk", |w| w.rows(talk).len() > 0 || first < 8).await;
    // The row that the person reads, as long as they are not at the end.
    let (mut reads, mut stayed) = (None::<RowId>, 0);
    for step in 0..14 {
        let what = luck.to(9);
        if std::env::var_os("NOVA_TRACE").is_some() {
            println!("step {step}: {what}, reads {reads:?}");
        }
        match what {
            0..3 => {
                drop(engine.take());
                let more = [3, 60, 300, 700][luck.to(4)];
                goes_on(folder.path(), &things[..1 + luck.to(2)], &mut luck, more);
                engine = Some(start(folder.path()));
            }
            3 => most.store([0, 3_000, 40_000, 200_000, 500_000][luck.to(5)], Relaxed),
            4 | 5 => {
                // Not the words of a turn: they go into one line when it is over.
                let plain = |row: &nova_desk::Row| matches!(&row.is, Is::Said(it) if it.text.starts_with("Said"));
                let rows: Vec<_> = w.desk.talk(talk).filter(plain).map(|row| row.id).collect();
                if !rows.is_empty() && w.desk.front() == View::Thing(talk) {
                    reads = Some(rows[luck.to(rows.len())]);
                    w.void.clear();
                    w.desk.reads_above(talk, true);
                    w.desk.scrolled_up(talk);
                }
            }
            6 => {
                reads = None;
                w.desk.reads_above(talk, false);
            }
            7 => {
                let front = w.desk.front();
                w.desk.go(View::Thing(if front == View::Thing(talk) { things[1] } else { talk }));
            }
            _ => {
                let says = ["say Live", "type 40", "think Hm\nsay More", "ran ls\nsay Done"][luck.to(4)];
                let text = format!("{says} {step}");
                let (item, files, chosen) = (ItemId::new(), vec![], vec![]);
                let act =
                    Act::Say { item, thing: talk, text, files, pick: None, how: How::Next, chosen, by_hand: vec![] };
                other.up.send(Up::Do(Do { id: ActId::new(), act })).unwrap();
            }
        }
        w.says();
        let ms = [0, 1, 5, 30, 90][luck.to(5)];
        let _ = timeout(Duration::from_millis(ms + 5), w.rests(ms + 5)).await;
        let _ = timeout(Duration::from_millis(5), other.rests(5)).await;
        reads = reads.filter(|_| !w.void.contains(&talk));
        if let Some(row) = reads {
            stayed += 1;
            assert!(w.rows(talk).contains(&row), "step {step}: the row that the person reads is gone");
        }
    }
    // One of them goes for good while the line is bad.
    if luck.to(2) == 0 {
        other.up.send(Up::Do(Do { id: ActId::new(), act: Act::Delete { id: things[2] } })).unwrap();
    }
    most.store(0, Relaxed);
    // Said last, so with it all that was said before is here. Its line may wait two seconds before it tries again.
    other.up.send(Up::Do(Do { id: ActId::new(), act: Act::Rename { id: talk, name: "Settled".into() } })).unwrap();
    w.until("the new name", |w| w.desk.thing(talk).is_some_and(|it| it.name == "Settled")).await;
    let idle = |w: &Window| things[..2].iter().all(|id| w.desk.thing(*id).is_some_and(|it| !it.busy()));
    w.until("the end of all turns", idle).await;
    w.rests(400).await;
    if let Some(row) = reads.filter(|_| !w.void.contains(&talk)) {
        assert!(w.rows(talk).contains(&row), "the row that the person reads is gone in the end");
    }
    other.rests(50).await;
    let mut fresh = Window::new(Local::of(folder.path()).unwrap(), 3);
    fresh.until_as("the end of all turns in a new window", idle, Some(&w)).await;
    fresh.rests(100).await;
    let mut there = things.map(|id| w.desk.thing(id).is_some());
    assert_eq!(there, things.map(|id| fresh.desk.thing(id).is_some()), "which of them are there");
    there[2] = false;
    for (thing, _) in things.iter().zip(there).filter(|it| it.1) {
        let (is, should) = (w.whole(*thing).await, fresh.whole(*thing).await);
        let at = is.iter().zip(&should).position(|(a, b)| a != b);
        let near = |all: &[String]| all.get(at.unwrap_or(0)).map(|it| it.chars().take(300).collect::<String>());
        assert!(at.is_none(), "row {at:?} is\n{:?} and should be\n{:?}", near(&is), near(&should));
        assert_eq!(is.len(), should.len(), "so many rows");
    }
    drop(engine);
    let [breaks, holes, most] = w.seen;
    [breaks, holes, most, stayed]
}

#[test]
fn after_long_breaks_a_talk_is_whole_and_who_reads_further_up_stays_there() {
    let number = |name: &str, usual| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual);
    let (rounds, first): (u64, u64) = (number("NOVA_ROUNDS", 24), number("NOVA_SEED", 1));
    let work: Vec<_> = (0..4)
        .map(|t| {
            std::thread::spawn(move || {
                let mut sum = [0; 4];
                for seed in (first..first + rounds).filter(|it| it % 4 == t) {
                    let alone = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build();
                    println!("seed {seed}");
                    let did = alone.unwrap().block_on(round(seed));
                    sum = [sum[0] + did[0], sum[1] + did[1], sum[2].max(did[2]), sum[3] + did[3]];
                }
                sum
            })
        })
        .collect();
    let all: Vec<_> = work.into_iter().map(|it| it.join().unwrap()).collect();
    let [breaks, holes, stayed] = [0, 1, 3].map(|n| all.iter().map(|it| it[n]).sum::<usize>());
    let most = all.iter().map(|it| it[2]).max();
    println!(
        "{rounds} rounds: {breaks} breaks, {holes} holes, {stayed} looks at the row that is read, {most:?} items at most"
    );
    assert!(rounds < 12 || holes > 3 && stayed > 3, "nothing was left out, so nothing was tried");
}

/// Who read further up in a talk and comes back after 3,000 steps gets what lies between by itself. A phone gets it without
/// what the steps said, and in pages that hold up nothing for longer than any other.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_that_missed_thousands_of_steps_gets_them_without_what_they_said() {
    let folder = tempfile::tempdir().unwrap();
    let (space, talk) = (WorkspaceId::new(), ThingId::new());
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let steps = |store: &mut Store, all: std::ops::Range<usize>| {
        let step = |n: usize| {
            let out = format!("test part_{n} ... ok, it took {} ms\n", n * 37 % 911).repeat(30);
            let target = format!("src/part_{n}.rs");
            let call =
                Call { tool: Tool::Run, target, result: "ok".into(), out, state: CallState::Done, ..Call::default() };
            if n % 100 == 99 { Body::Ended(Ended { why: Why::Done, ..Ended::default() }) } else { Body::Call(call) }
        };
        let add = |w: &mut nova_store::Write| {
            all.clone().try_for_each(|n| w.add(talk, ItemId::new(), None, step(n)).map(drop))
        };
        store.write(Keep::Soon, add).unwrap();
    };
    store
        .write(Keep::Soon, |w| {
            w.put_workspace(Workspace::new(space, "Work".into(), None, 1))?;
            let kind = Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
            w.put_thing(Thing::new(talk, space, kind, "Session".into(), 1)).map(drop)
        })
        .unwrap();
    steps(&mut store, 0..300);
    drop(store);
    let engine = start(folder.path());
    let mut both = [false, true].map(|less| {
        let mut w = Window::new(Local::of(folder.path()).unwrap(), 1 + u8::from(less));
        if less {
            w.desk.asks_for_less();
        }
        w
    });
    for w in &mut both {
        w.until("the list", |w| w.desk.thing(talk).is_some()).await;
        w.desk.go(View::Thing(talk));
        w.says();
        w.until("the talk", |w| w.rows(talk).len() > 0).await;
        w.rests(100).await;
        w.desk.reads_above(talk, true);
        w.older = [0; 3];
    }
    drop(engine);
    steps(&mut Store::open(&folder.path().join("nova.db")).unwrap(), 300..3_300);
    let _engine = start(folder.path());
    let mut took = vec![];
    for w in &mut both {
        w.until("its end", |w| w.seen[1] > 0).await;
        w.until("all that lay between", |w| w.desk.is_all_here(talk)).await;
        w.rests(400).await;
        took.push(w.older);
    }
    println!("pages, bytes and the largest page: a window {:?}, a phone {:?}", took[0], took[1]);
    let [[_, all, _], [_, few, largest]] = took[..] else { panic!("two") };
    assert!(few * 3 < all && largest < 100_000, "{took:?}");
    let rows = |w: &Window| w.desk.talk(talk).map(|it| (it.id, it.inside, it.wrong)).collect::<Vec<_>>();
    assert_eq!(rows(&both[0]), rows(&both[1]));
}
