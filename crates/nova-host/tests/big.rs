//! A person's work after years: 5,000 threads, one with 100,000 items. The limits here are far above what it takes, so
//! that a busy computer does not fail them. `cargo nextest run -p nova-host --release --no-capture big` prints the times.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use nova_store::{Keep, Store};
use std::{path::Path, time::Instant};

// An unoptimised SQLite takes more than a minute to fill all that, so a plain test run gets a fifth of it.
/// And Nova, the main agent.
const THREADS: usize = if cfg!(debug_assertions) { 1_000 } else { 5_000 };
const ITEMS: usize = if cfg!(debug_assertions) { 20_000 } else { 100_000 };

/// Words as people use them: a few again and again, thousands now and then.
fn talk(n: usize) -> String {
    let parts =
        ["ba", "re", "sto", "ki", "lum", "ner", "pa", "tri", "von", "de", "sa", "gil", "mo", "fe", "chu", "wen"];
    let word = |i: usize| {
        let luck = (n * 40 + i).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 24;
        // The lower one of three numbers, so that small ones come often.
        let which = (luck & 0x3FFF).min(luck >> 14 & 0x3FFF).min(luck >> 28 & 0x3FFF);
        [which & 15, which >> 4 & 15, which >> 8 & 15, which >> 12 & 15].map(|it| parts[it]).concat()
    };
    (0..40).map(word).collect::<Vec<_>>().join(" ")
}

/// One thread has all the items.
fn fill(folder: &Path) -> ThingId {
    fill_with(folder, THREADS, ITEMS, 1)
}

/// The items are in the first `among` threads. In more than one they are messages in many words.
fn fill_with(folder: &Path, threads: usize, items: usize, among: usize) -> ThingId {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let words = ["river", "engine", "button", "window", "garden", "signal", "copper", "letter", "winter", "market"];
    let sentence = |n: usize| (0..40).map(|i| words[(n / 7 + i * i + n) % 10]).collect::<Vec<_>>().join(" ");
    let workspace = WorkspaceId::new();
    let made = store.write(Keep::Soon, |w| {
        let (name, now) = ("Work".into(), w.now);
        w.put_workspace(Workspace {
            id: workspace,
            rev: 0,
            name,
            folder: None,
            closed: false,
            made: now,
            skills_off: vec![],
        })?;
        let mut all = vec![];
        for n in 0..threads {
            let id = ThingId::new();
            all.push(id);
            w.put_thing(Thing {
                line: sentence(n),
                mark: Mark::Seen,
                settled: n % 3 == 0,
                ..Thing::new(
                    id,
                    workspace,
                    Kind::Thread { pick: Some(pick("fine")) },
                    format!("Thread {n} about the {}", words[n % 10]),
                    now,
                )
            })?;
        }
        for n in 0..items {
            let text = if among > 1 { talk(n) } else { sentence(n) };
            let text = if n == items / 2 { format!("{text} needle") } else { text };
            let body = match n % 10 {
                5.. if among > 1 => Body::Words { text, done: true },
                0 => Body::Said(Said {
                    by: Who::Me,
                    text,
                    files: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![],
                    left_out: false,
                }),
                1..5 => Body::Words { text, done: true },
                _ => Body::Call(Call {
                    out: String::new(),
                    tool: Tool::Read,
                    target: format!("src/{n}.rs"),
                    result: "120 lines".into(),
                    state: CallState::Done,
                    took: Some(12),
                    ..Call::default()
                }),
            };
            w.add(all[n % among], ItemId::new(), None, body)?;
        }
        Ok(all[0])
    });
    made.unwrap().0
}

struct Watch(Instant);

impl Watch {
    fn lap(&mut self, what: &str, most: u128) {
        let took = self.0.elapsed();
        println!("{what}: {:.1} ms", took.as_secs_f64() * 1000.0);
        assert!(took.as_millis() < most, "{what} took {took:?}");
        self.0 = Instant::now();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn big_work_stays_quick() {
    let folder = tempfile::tempdir().unwrap();
    let thing = fill(folder.path());
    println!("file: {} MB", std::fs::metadata(folder.path().join("nova.db")).unwrap().len() >> 20);

    let mut time = Watch(Instant::now());
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.until("every row", |w| w.things.len() == THREADS + 1).await;
    time.lap("host starts, window has the whole list", 5_000);
    w.look_at(thing).await;
    assert_eq!(w.items[&thing].len(), 100);
    time.lap("open the long thread at its end", 500);
    let find = |text: &str, id| w.send(Up::Get { id, get: Get::Find { text: text.into(), count: 50 } });
    find("needle", 1);
    w.until("found", |w| w.got.len() == 1).await;
    time.lap("find one word in it", 500);
    assert!(matches!(&w.got[0], Got::Find(f) if f.len() == 1 && f[0].around.contains("needle")));
    let find = |text: &str, id| w.send(Up::Get { id, get: Get::Find { text: text.into(), count: 50 } });
    find("river wind", 2);
    w.until("found", |w| w.got.len() == 2).await;
    time.lap("find two words that are everywhere", 5_000);
    w.send(Up::Get { id: 3, get: Get::Older { thing, before: ITEMS as u64 / 2, count: 100 } });
    w.until("older", |w| w.got.len() == 3).await;
    time.lap("100 items out of the middle", 500);

    let other = *w.things.keys().find(|t| **t != thing).unwrap();
    for _ in 0..50 {
        w.ok(Act::Rename { id: other, name: "Another name".into() }).await;
    }
    time.lap("50 acts, each on the disk before its answer", 5_000);
    // Most of a turn are programs that it starts, git above all, and a busy computer takes seconds for those. So a short
    // session says how long one takes at this moment, and the least of eight counts.
    let short = w.thread().await;
    let mut least = [f64::MAX; 2];
    for turn in 1..=8 {
        for (it, least) in [short, thing].into_iter().zip(&mut least) {
            let began = Instant::now();
            w.say(it, "say hello").await;
            w.ended(it, turn).await;
            *least = least.min(began.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let [few, many] = least;
    println!("a whole turn: {few:.1} ms in a short session, {many:.1} ms in the long one");
    assert!(many < few * 2.0, "a turn takes {many} ms in a long session and {few} ms in a short one");
    time.0 = Instant::now();
    let mut two = Window::open(folder.path());
    two.until("every row", |w| w.things.len() == THREADS + 2).await;
    time.lap("a second window has the whole list", 3_000);
    w.ok(Act::Delete { id: thing }).await;
    time.lap("delete it with everything in it", 500);
    // It is cleared away while others work. The longest one of them had to wait says whether that is in small steps.
    let db = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
    let clears = || db.query_row("SELECT count(*) FROM clearing", [], |r| r.get::<_, i64>(0)).unwrap() > 0;
    assert!(clears(), "it was over at once, so this shows nothing");
    let start = Instant::now();
    let mut acts = vec![];
    while clears() {
        let began = Instant::now();
        w.ok(Act::Rename { id: other, name: format!("Name {}", acts.len()) }).await;
        acts.push(began.elapsed().as_secs_f64() * 1000.0);
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    acts.sort_by(f64::total_cmp);
    let whole = start.elapsed().as_secs_f64() * 1000.0;
    let (middle, most, longest) = (acts[acts.len() / 2], acts[acts.len() * 19 / 20], acts[acts.len() - 1]);
    println!(
        "cleared away in {whole:.0} ms, meanwhile {} acts: usual {middle:.1} ms, 19 of 20 within {most:.1} ms, longest {longest:.1} ms",
        acts.len()
    );
    // One of them can meet a moment in which the computer does something else.
    assert!(most < whole / 20.0 && longest < whole / 2.0, "acts waited {most} and {longest} ms of the {whole} ms");
}

/// For `docs/proof/raw/host/rest.ps1`, which measures the host at rest on such a folder.
#[test]
#[ignore = "only makes the folder that NOVA_BIG names"]
fn fill_a_folder() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_BIG").expect("a folder"));
    std::fs::create_dir_all(&folder).unwrap();
    fill(&folder);
}

/// For `from_the_key_to_the_picture` in the window: 100 sessions with 20,000 messages.
#[test]
#[ignore = "only makes the folder that NOVA_BIG names"]
fn fill_a_folder_with_sessions() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_BIG").expect("a folder"));
    std::fs::create_dir_all(&folder).unwrap();
    fill_with(&folder, 100, 20_000, 100);
}

/// Also for `rest.ps1`: a window with the whole list and the long thread, first at rest, then with an agent that streams.
#[tokio::test]
#[ignore = "needs a host on the folder that NOVA_BIG names"]
async fn a_window_stays_open() {
    let mut w = Window::open(Path::new(&std::env::var("NOVA_BIG").expect("a folder")));
    w.until("every row", |w| w.things.len() == THREADS + 1).await;
    let thing = w.things.values().find(|t| t.name.starts_with("Thread 0 ")).unwrap().id;
    w.look_at(thing).await;
    println!("REST");
    w.wait(16_000).await;
    w.say(thing, "type 100000").await;
    println!("WORK");
    w.wait(16_000).await;
    println!("{} pieces came in 16 s", w.grown);
}

/// Run by window/tests/scale.py. Keep fixture creation outside the timed run.
#[test]
#[ignore = "release fixtures"]
fn scale_seed() {
    let root = std::env::var_os("NOVA_SCALE").unwrap();
    for (threads, items) in [(20, 5000), (300, 5000), (3000, 5000), (3000, 1_000_000)] {
        let folder = Path::new(&root).join(format!("{threads}-{items}"));
        std::fs::create_dir(&folder).unwrap();
        let id = fill_with(&folder, threads, 5000, 1);
        let mut store = Store::open(&folder.join("nova.db")).unwrap();
        // A transaction keeps every changed item for listeners. A lifetime of work arrives in batches.
        for from in (5000..items).step_by(1000) {
            store
                .write(Keep::Soon, |w| {
                    for i in from..from + 1000 {
                        let text = format!("The work in this thread continued at step {i}.");
                        w.add(id, ItemId::new(), None, Body::Words { text, done: true })?;
                    }
                    Ok(())
                })
                .unwrap();
        }
        store
            .write(Keep::Soon, |w| {
                assert_eq!(w.last(id)?, items as u64);
                let mut first = w.thing(id)?.unwrap();
                first.settled = false;
                first.touched = w.now;
                w.put_thing(first)
            })
            .unwrap();
    }
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "release measurements"]
async fn scale_host() {
    let root = std::env::var_os("NOVA_SCALE").unwrap();
    for (threads, items) in [(20, 5000), (300, 5000), (3000, 5000), (3000, 1_000_000)] {
        let folder = Path::new(&root).join(format!("{threads}-{items}"));
        let db = folder.join("nova.db");
        assert!(db.is_file());
        // Opening with the current library would migrate the old host's fixture before it runs.
        let binary = std::env::var_os("NOVA_SCALE_HOST");
        for _ in 0..if binary.is_none() { 5 } else { 0 } {
            let start = Instant::now();
            let store = Store::open(&db).unwrap();
            println!("threads={threads} items={items} open_us={}", start.elapsed().as_micros());
            drop(store);
        }
        if items == 1_000_000 {
            continue;
        }
        let host = match binary {
            Some(exe) => Engine::launch(std::process::Command::new(exe), &folder, &["--pretend"]),
            None => Engine::start(&folder),
        };
        let mut w = Window::open(&folder);
        w.received = Some(0);
        w.until("all rows", |w| w.things.len() == threads + 1).await;
        let thing = w.things.values().find(|t| t.name.starts_with("Thread 0 ")).unwrap().id;
        w.look_at(thing).await;
        assert_eq!(w.items[&thing].len(), 100);
        println!("threads={threads} initial_bytes={}", w.received.unwrap());
        let usage = || {
            let out = std::process::Command::new("ps")
                .args(["-o", "time=,rss=", "-p", &host.pid().to_string()])
                .output()
                .unwrap();
            assert!(out.status.success());
            let line = String::from_utf8(out.stdout).unwrap();
            let mut parts = line.split_whitespace();
            let seconds = parts.next().unwrap().split(':').fold(0., |a, v| a * 60. + v.parse::<f64>().unwrap());
            (seconds, parts.next().unwrap().parse::<u64>().unwrap())
        };
        for turn in 1..=3 {
            let grown = w.grown;
            w.received = Some(0);
            let before = usage().0;
            let start = Instant::now();
            w.say(thing, "stream 3").await;
            w.until("first piece", |w| w.grown > grown).await;
            let first = w.received.unwrap();
            let began = Instant::now();
            w.wait(2000).await;
            let rate = (w.received.unwrap() - first) as f64 * 60. / began.elapsed().as_secs_f64();
            assert!(w.busy(thing) && rate > 0.);
            println!("threads={threads} streaming_bytes_per_minute={rate:.0}");
            w.ended(thing, turn).await;
            let elapsed = start.elapsed().as_secs_f64();
            let (cpu, rss) = usage();
            assert!(w.grown > grown);
            println!(
                "threads={threads} seconds={elapsed:.3} cpu_ms={:.0} rss_kib={rss} bytes={} grown={}",
                (cpu - before) * 1000.,
                w.received.unwrap(),
                w.grown - grown
            );
        }
    }
}
