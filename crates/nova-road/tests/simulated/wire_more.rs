//! What the first file did not ask: many commands at once, a reply behind a large transfer, a file in pieces.
//! WIRE_LINES, WIRE_WAYS and WIRE_SEED as there. WIRE_PANES=1/10 is one session open of ten that work.
use super::*;
use crate::company::{Host, Memory};
use nova_link::Local;
use nova_model::{Get, Got, Up};
use std::collections::BTreeMap;

type Down1 = mpsc::Receiver<Down>;

fn spread(mut all: Vec<f64>) -> String {
    if all.is_empty() {
        return "none".into();
    }
    all.sort_by(f64::total_cmp);
    let at = |p: f64| all[((all.len() - 1) as f64 * p).round() as usize];
    format!("middle {:.0} p95 {:.0} most {:.0} ms of {}", at(0.5), at(0.95), at(1.), all.len())
}

fn ms(it: Duration) -> f64 {
    it.as_secs_f64() * 1000.
}

/// Reads until nothing comes for a second.
async fn quiet(down: &mut Down1) {
    while timeout(Duration::from_secs(1), down.recv()).await.is_ok_and(|it| it.is_some()) {}
}

fn run(it: impl Future<Output = ()>) {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    runtime.enable_all().start_paused(true).build().expect("runtime").block_on(it);
}

/// `panes` sessions open in the far window of `total` whose command prints, and one more where words come.
async fn printing(on: &str, by: &str, panes: usize, total: usize, letters: usize) {
    way(by);
    let net = line(on);
    let host = Host::start(&net, 0, "host").await;
    let client = device(&net, 1).await;
    let mut near = Window::new(Local::of(host.dir.path()).expect("local"), Saved::new(), 5);
    steps(&mut near, |w| w.listed && w.here() && w.agents).await;
    let mut all = vec![];
    for n in 0..=total {
        let id = near.desk.new_tab(Strip::Agent);
        near.say(id, &format!("say ready {n}")).expect("say");
        steps(&mut near, |w| w.has(id, &format!("ready {n}"))).await;
        all.push(id);
    }
    let words = all.pop().expect("one");
    let (up, mut down) = connect(host.pair(&client).await, "score");
    let ask = |it: Up| up.send(it).expect("line");
    ask(Up::Watch { since: None });
    for thing in all.iter().take(panes).chain([&words]) {
        ask(Up::Open { thing: *thing, since: None, last: 100 });
    }
    quiet(&mut down).await;
    // The last one that is said to is the one in sight here, so here its words are heard as well.
    for id in &all {
        near.say(*id, &format!("sleep 5000\nbuilds 80 {letters}")).expect("say");
    }
    near.say(words, "sleep 5000\nstream 20").expect("say");
    let begun = Instant::now();
    let mut far: BTreeMap<(ItemId, u64), Instant> = BTreeMap::new();
    let mut took = None;
    let (mut prints, mut decoded) = (0usize, 0usize);
    let hears = async {
        let until = begun + Duration::from_secs(26);
        loop {
            if took.is_none() && begun.elapsed() > Duration::from_secs(4) {
                took = Some(Took::new(&net));
            }
            let Ok(it) = tokio::time::timeout_at(until, down.recv()).await else { break };
            match it.expect("line") {
                Down::Grow { item, at, .. } => _ = far.insert((item, at), Instant::now()),
                Down::Items { items, .. } => {
                    prints += 1;
                    decoded += serde_json::to_vec(&items).expect("words").len();
                }
                _ => {}
            }
        }
    };
    let here = async {
        let _ = timeout(Duration::from_secs(26), async {
            loop {
                near.step().await.expect("message")
            }
        })
        .await;
    };
    tokio::join!(hears, here);
    let one_way = Duration::from_millis(match on {
        "lan" => 1,
        "bad" => 150,
        "far" => 75,
        _ => 30,
    });
    let late: Vec<_> = far
        .iter()
        .filter_map(|(key, at)| Some(ms(at.saturating_duration_since(*near.pieces.get(key)? + one_way))))
        .collect();
    println!(
        "{on:>5} {by:>7} | {panes:>2} open of {total:>2} printing, {letters:>4} letters | {} | items {prints} {decoded} B | word late by {} of {}",
        took.expect("begun").say(),
        spread(late),
        near.pieces.len(),
    );
    drop((up, down, near));
    host.end().await;
    client.close().await;
}

#[test]
#[ignore = "a measurement"]
fn prints() {
    for on in list("WIRE_LINES", "good,slow") {
        for by in list("WIRE_WAYS", "base") {
            for panes in list("WIRE_PANES", "0/1,1/1,1/10,4/10,10/10,50/50") {
                let (panes, total) = panes.split_once('/').expect("open/all");
                for letters in list("WIRE_LETTERS", "120,4000,6000") {
                    let n = |it: &str| it.parse().expect("a number");
                    run(printing(&on, &by, n(panes), n(total), n(&letters)));
                }
            }
        }
    }
}

const NOTHING: Get = Get::Older { thing: ThingId(uuid::Uuid::nil()), before: 0, count: 0 };

fn small(up: &mpsc::UnboundedSender<Up>, id: u64) {
    up.send(Up::Get { id, get: NOTHING }).expect("line");
}

/// The list of a first connect comes. What is asked for meanwhile: a small reply, and the newest talk.
async fn behind(on: &str, by: &str, size: usize) {
    way(by);
    let net = line(on);
    let dir = tempfile::tempdir().expect("folder");
    let all = fill(dir.path(), size, 2_000);
    let newest = *all.last().expect("one");
    let host = bind(&net, 0, &Memory::new()).await;
    let door = Box::new(host.door());
    let host = Host::in_folder(host, "host", dir, door);
    let client = device(&net, 1).await;
    let (up, mut down) = connect(host.pair(&client).await, "score");
    // Without a list, to compare.
    up.send(Up::Open { thing: newest, since: None, last: 1 }).expect("line");
    quiet(&mut down).await;
    up.send(Up::Close { thing: newest }).expect("line");
    let at = Instant::now();
    small(&up, 1);
    while !matches!(down.recv().await.expect("line"), Down::Got { id: 1, .. }) {}
    let idle = ms(at.elapsed());
    let begun = Instant::now();
    up.send(Up::Watch { since: None }).expect("line");
    let (mut asked, mut reply, mut talk, mut newest_row, mut whole) = (None, None, None, None, None);
    let mut rows = 0;
    while reply.is_none() || talk.is_none() || whole.is_none() {
        match down.recv().await.expect("line") {
            Down::Rows { rows: some, .. } => {
                rows += some.len();
                if some.iter().any(|it| it.id() == Some(newest.0)) {
                    newest_row = Some(ms(begun.elapsed()));
                }
                if asked.is_none() {
                    asked = Some(Instant::now());
                    small(&up, 2);
                    up.send(Up::Open { thing: newest, since: None, last: 100 }).expect("line");
                }
                if rows > size {
                    whole = Some(ms(begun.elapsed()));
                }
            }
            Down::Got { id: 2, .. } => reply = asked.map(|at| ms(at.elapsed())),
            Down::Items { rev, .. } if rev > 0 => talk = asked.map(|at| ms(at.elapsed())),
            _ => {}
        }
    }
    println!(
        "{size:>6} {on:>5} {by:>10} | reply alone {idle:.0} ms, behind the list {:.0} ms, newest talk whole {:.0} ms | newest row {:.0} ms, list {:.0} ms",
        reply.unwrap_or(-1.),
        talk.unwrap_or(-1.),
        newest_row.unwrap_or(-1.),
        whole.unwrap_or(-1.)
    );
    drop((up, down));
    host.end().await;
    client.close().await;
}

#[test]
#[ignore = "a measurement"]
fn replies() {
    for size in list("WIRE_SIZES", "100,2000") {
        for on in list("WIRE_LINES", "good,loss,slow,bad") {
            for by in list("WIRE_WAYS", "base,lane,256k,1m,window") {
                run(behind(&on, &by, size.parse().expect("a number")));
            }
        }
    }
}

/// A file of this computer is read at the other one, in pieces of 128 KB of which `ahead` are asked for at once.
async fn file(on: &str, by: &str, ahead: usize) {
    const SIZE: u64 = 3 << 20;
    way(by);
    let net = line(on);
    let host = Host::start(&net, 0, "host").await;
    let client = device(&net, 1).await;
    let piece = nova_host::PIECE_NOW.load(Relaxed);
    let name = host.dir.path().join("picture.bin");
    std::fs::write(&name, vec![7u8; SIZE as usize]).expect("file");
    let mut near = Window::new(Local::of(host.dir.path()).expect("local"), Saved::new(), 5);
    steps(&mut near, |w| w.listed && w.here() && w.agents).await;
    let id = near.desk.new_tab(Strip::Agent);
    near.say(id, "say hello").expect("say");
    steps(&mut near, |w| w.has(id, "hello")).await;
    let (up, mut down) = connect(host.pair(&client).await, "score");
    up.send(Up::Open { thing: id, since: None, last: 100 }).expect("line");
    quiet(&mut down).await;
    near.say(id, "stream 600").expect("say");
    let ask = |n: u64| {
        let get = Get::File { thing: id, name: name.display().to_string(), at: n * piece };
        up.send(Up::Get { id: 10 + n, get }).expect("line");
    };
    let took = Took::new(&net);
    let (mut next, mut got, all) = (0u64, 0u64, SIZE / piece);
    while next < ahead as u64 {
        ask(next);
        next += 1;
    }
    let mut far: BTreeMap<(ItemId, u64), Instant> = BTreeMap::new();
    let far_all = async {
        while got < all {
            match down.recv().await.expect("line") {
                Down::Got { got: Ok(Got::File(_)), .. } => {
                    got += 1;
                    if next < all {
                        ask(next);
                        next += 1;
                    }
                }
                Down::Got { got: Err(no), .. } => panic!("{no:?}"),
                Down::Grow { item, at, .. } => _ = far.insert((item, at), Instant::now()),
                _ => {}
            }
        }
    };
    tokio::select! {
        () = far_all => {}
        () = async { loop { near.step().await.expect("message") } } => {}
    }
    let one_way = Duration::from_millis(if on == "bad" { 150 } else { 30 });
    let late: Vec<_> = far
        .iter()
        .filter_map(|(key, at)| Some(ms(at.saturating_duration_since(*near.pieces.get(key)? + one_way))))
        .collect();
    println!("{on:>5} {by:>7} | file of 3 MB, {ahead} ahead | {} | word late by {}", took.say(), spread(late));
    drop((up, down, near));
    host.end().await;
    client.close().await;
}

#[test]
#[ignore = "a measurement"]
fn files() {
    for on in list("WIRE_LINES", "good,loss,slow,bad") {
        for by in list("WIRE_WAYS", "base,1m") {
            for ahead in list("WIRE_AHEAD", "1,4") {
                run(file(&on, &by, ahead.parse().expect("a number")));
            }
        }
    }
}

/// The same first list on this computer, over its own pipe. Real time: what of it is the wire and what is the desk.
#[test]
#[ignore = "a measurement"]
fn here() {
    for size in list("WIRE_SIZES", "100,2000,20000") {
        let size: usize = size.parse().expect("a number");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        runtime.block_on(async {
            let net = line("lan");
            let dir = tempfile::tempdir().expect("folder");
            fill(dir.path(), size, 100);
            let host = bind(&net, 0, &Memory::new()).await;
            let door = Box::new(host.door());
            let host = Host::in_folder(host, "host", dir, door);
            let road = || Local::of(host.dir.path()).expect("local");
            let mut warm = Window::new(road(), Saved::new(), 5);
            steps(&mut warm, |w| w.listed && w.here()).await;
            drop(warm);
            let (mut wire, mut desk) = (vec![], vec![]);
            for n in 0..7 {
                let at = std::time::Instant::now();
                let (up, mut down) = connect(road(), "score");
                up.send(Up::Watch { since: None }).expect("line");
                let mut rows = 0;
                while rows <= size {
                    if let Down::Rows { rows: some, .. } = down.recv().await.expect("line") {
                        rows += some.len();
                    }
                }
                wire.push(ms(at.elapsed()));
                drop((up, down));
                let at = std::time::Instant::now();
                let mut w = Window::new(road(), Saved::new(), n);
                steps(&mut w, |w| w.listed && w.here()).await;
                desk.push(ms(at.elapsed()));
            }
            println!("{size:>6} here | the wire alone {} | with a desk {}", spread(wire), spread(desk));
            host.end().await;
        });
    }
}

/// A second window of the same computer that shows nothing, as the hidden small one: `none`, `idle` (a line and no list) or
/// `whole`. `busy` sessions work, each with a step every `every` ms. The first window has one of them open.
async fn second(on: &str, busy: usize, every: u64, with: &str, hours: i64) {
    way("base");
    let net = line(on);
    let dir = tempfile::tempdir().expect("folder");
    let all = fill(dir.path(), busy.max(1), 0);
    {
        // The hours in which each of them worked before go along with its row.
        let mut store = Store::open(&dir.path().join("nova.db")).expect("store");
        let old = store.write(Keep::Soon, |w| {
            for id in &all {
                let mut it = w.thing(*id)?.expect("there");
                it.times.hours = (1..=hours).rev().map(|h| (w.now / 3_600_000 - h, 1_234_567 + h)).collect();
                w.put_thing(it)?;
            }
            Ok(())
        });
        old.expect("history");
    }
    // What the engine writes down goes by the clock of the computer. Here that goes with Tokio's.
    let clock = tokio::spawn(async {
        let (from, real) = (Instant::now(), std::time::Instant::now());
        loop {
            let ahead = from.elapsed().as_millis() as i64 - real.elapsed().as_millis() as i64;
            nova_store::AHEAD.store(ahead, Relaxed);
            sleep(Duration::from_millis(250)).await;
        }
    });
    let host = bind(&net, 0, &Memory::new()).await;
    let door = Box::new(host.door());
    let host = Host::in_folder(host, "host", dir, door);
    let client = device(&net, 1).await;
    let mut near = Window::new(Local::of(host.dir.path()).expect("local"), Saved::new(), 5);
    steps(&mut near, |w| w.listed && w.here() && w.agents).await;
    let mut far = Window::new(host.pair(&client).await, Saved::new(), 6);
    steps(&mut far, |w| w.listed && w.here() && w.agents).await;
    far.open(all[0]).await.expect("open");
    rest(&mut far).await;
    let road = || client.road(host.device.id()).expect("paired");
    let mut whole = None;
    let mut idle = None;
    match with {
        "whole" => {
            let mut it = Window::new(road(), Saved::new(), 7);
            steps(&mut it, |w| w.listed && w.here() && w.agents).await;
            whole = Some(it);
        }
        "idle" => idle = Some(connect(road(), nova_model::SMALL)),
        _ => {}
    }
    const LONG: u64 = 300;
    if busy > 0 {
        for (n, id) in all.iter().enumerate() {
            let mut script = format!("sleep {}", 5_000 + n as u64 * every / busy as u64);
            for k in 0..(LONG + 20) * 1000 / every {
                let what = format!("cargo test -p crate-{k} -- {}", words(n * 1000 + k as usize, 3));
                // Half of the time it runs, and half of it the agent thinks.
                script += &format!("\nrun {what}\nsleep {}\nran {what} => ok\nsleep {}", every / 2, every / 2);
            }
            near.say(*id, &script).expect("say");
        }
    }
    let warm = Instant::now() + Duration::from_secs(20);
    let end = warm + Duration::from_secs(LONG);
    let mut took = None;
    let reads = |mut w: Window| async move {
        while let Ok(it) = tokio::time::timeout_at(end, w.step()).await {
            it.expect("message");
        }
        w
    };
    let other = async {
        match whole.take() {
            Some(it) => Some(reads(it).await),
            None => None,
        }
    };
    let counts = async {
        tokio::time::sleep_until(warm).await;
        took = Some(Took::new(&net));
        tokio::time::sleep_until(end).await;
        took.take().expect("begun").say()
    };
    let idles = async {
        if let Some((_, down)) = &mut idle {
            let _ = tokio::time::timeout_at(end, async { while down.recv().await.is_some() {} }).await;
        }
    };
    let (near, far, other, said, ()) = tokio::join!(reads(near), reads(far), other, counts, idles);
    let bytes: f64 = said.split_whitespace().next().and_then(|it| it.parse().ok()).expect("bytes");
    println!(
        "{on:>5} | {busy:>2} work, a step in {every:>5} ms, {hours:>2} hours before | second {with:>5} | {said} | {:.1} MB an hour",
        bytes * 3600. / LONG as f64 / 1e6
    );
    clock.abort();
    nova_store::AHEAD.store(0, Relaxed);
    drop((near, far, other, idle));
    host.end().await;
    client.close().await;
}

#[test]
#[ignore = "a measurement"]
fn seconds() {
    for on in list("WIRE_LINES", "good") {
        for busy in list("WIRE_BUSY", "0,1,5,20") {
            for every in list("WIRE_EVERY", "2000,5000,15000") {
                for hours in [3, 40] {
                    for with in ["none", "idle", "whole"] {
                        let n = |it: &str| it.parse::<u64>().expect("a number");
                        run(second(&on, n(&busy) as usize, n(&every), with, hours));
                    }
                }
            }
        }
    }
}

/// The first connect of a new device with one window, and with the small one beside it, which keeps a list of its own.
async fn both(on: &str, size: usize, two: bool) {
    way("base");
    let net = line(on);
    let dir = tempfile::tempdir().expect("folder");
    fill(dir.path(), size, 100);
    let host = bind(&net, 0, &Memory::new()).await;
    let door = Box::new(host.door());
    let host = Host::in_folder(host, "host", dir, door);
    let client = device(&net, 1).await;
    let road = host.pair(&client).await;
    let took = Took::new(&net);
    let mut first = Window::new(road, Saved::new(), 3);
    let listed = |w: &Window| w.listed && w.here();
    let mut beside = two.then(|| Window::new(client.road(host.device.id()).expect("paired"), Saved::new(), 4));
    let mut said = String::new();
    let one = async {
        steps(&mut first, listed).await;
        said = took.say();
    };
    let other = async {
        if let Some(it) = &mut beside {
            steps(it, listed).await;
        }
    };
    tokio::join!(one, other);
    println!("{size:>6} {on:>5} | two {two:>5} | the first window has its list {said}");
    drop((first, beside));
    host.end().await;
    client.close().await;
}

#[test]
#[ignore = "a measurement"]
fn boths() {
    for size in list("WIRE_SIZES", "2000") {
        for on in list("WIRE_LINES", "good,loss,slow,bad") {
            for two in [false, true] {
                run(both(&on, size.parse().expect("a number"), two));
            }
        }
    }
}
