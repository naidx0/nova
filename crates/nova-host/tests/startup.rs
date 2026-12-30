//! MEASURE ONLY. From the start of the engine to the whole list at a window, and its first moments, at several sizes.
//! `NOVA_START=<folder> cargo test --release -p nova-host --features nova-host/pretend --test all startup:: -- --ignored --nocapture`
#![allow(clippy::unwrap_used, clippy::pedantic)]

use crate::desk::*;
use nova_model::*;
use nova_store::{Keep, Store, Turn};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const DAY: Ms = 86_400_000;

fn root() -> PathBuf {
    std::env::var_os("NOVA_START").expect("a folder").into()
}

fn sizes() -> Vec<(usize, usize)> {
    let all = std::env::var("NOVA_SIZES").unwrap_or("100:10000,2000:100000,20000:600000".into());
    all.split(',').map(|it| it.split_once(':').unwrap()).map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).collect()
}

fn text(n: usize, words: usize) -> String {
    let all = ["ba", "re", "sto", "ki", "lum", "ner", "pa", "tri", "von", "de", "sa", "gil", "mo", "fe", "chu", "wen"];
    let word = |i: usize| {
        let luck = (n * 40 + i).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 24;
        let which = (luck & 0x3FFF).min(luck >> 14 & 0x3FFF).min(luck >> 28 & 0x3FFF);
        [which & 15, which >> 4 & 15, which >> 8 & 15].map(|it| all[it]).concat()
    };
    (0..words).map(word).collect::<Vec<_>>().join(" ")
}

/// Sessions of a year, the newest today: a tenth of what each says is a wish, half are steps, and each ten end a turn.
fn seed(folder: &Path, threads: usize, items: usize) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("seldom"), "").unwrap();
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let now = nova_store::now();
    let spaces: Vec<_> = (0..(threads / 50).clamp(3, 200)).map(|_| WorkspaceId::new()).collect();
    let age = |n: usize| (n as Ms) * 365 * DAY / threads as Ms;
    let ids: Vec<ThingId> = (0..threads).map(|_| ThingId::new()).collect();
    store
        .write(Keep::Soon, |w| {
            for (at, id) in spaces.iter().enumerate() {
                let (name, folder) = (format!("Project {at}"), None);
                w.put_workspace(Workspace { id: *id, rev: 0, name, folder, closed: false, made: now, skills_off: vec![] })?;
            }
            Ok(())
        })
        .unwrap();
    for from in (0..threads).rev().step_by(500) {
        store
            .write(Keep::Soon, |w| {
                for n in (from.saturating_sub(499)..=from).rev() {
                    let pick = Some(Pick { agent: "pretend".into(), model: Some("fine".into()), effort: None });
                    w.now = now - age(n);
                    w.put_thing(Thing {
                        line: text(n, 12),
                        mark: Mark::Seen,
                        settled: n % 10 != 0,
                        ..Thing::new(ids[n], spaces[n % spaces.len()], Kind::Thread { pick }, text(n + 7, 6), now - age(n))
                    })?;
                }
                Ok(())
            })
            .unwrap();
    }
    let each = items / threads;
    let mut made = 0;
    for part in ids.iter().enumerate().collect::<Vec<_>>().chunks((2_000 / each).max(1)) {
        store
            .write(Keep::Soon, |w| {
                for (n, id) in part {
                    for i in 0..each {
                        made += 1;
                        w.now = now - age(*n) - ((each - i) as Ms) * 20_000;
                        let body = match i % 10 {
                            0 => Body::Said(Said {
                                by: Who::Me,
                                text: text(made, 30),
                                files: vec![],
                                pick: None,
                                sent: Sent::Taken,
                                answers: vec![],
                                left_out: false,
                            }),
                            1 | 5 | 8 => Body::Words { text: text(made, 60), done: true },
                            9 => Body::Ended(Ended {
                                why: Why::Done,
                                took: 60_000,
                                agent: "pretend".into(),
                                spent: Some(Spent { input: Some(1000), output: Some(100), ..Spent::default() }),
                                ..Ended::default()
                            }),
                            _ => Body::Call(Call {
                                out: text(made, 100),
                                tool: Tool::Read,
                                target: format!("src/{made}.rs"),
                                result: "120 lines".into(),
                                state: CallState::Done,
                                took: Some(12),
                                ..Call::default()
                            }),
                        };
                        w.add(**id, ItemId::new(), None, body)?;
                    }
                }
                Ok(())
            })
            .unwrap();
    }
    drop(store);
    // What a person asked for in ninety days, with what came of it.
    let mut db = rusqlite::Connection::open(folder.join("nova.db")).unwrap();
    let tx = db.transaction().unwrap();
    for n in 0..threads * 5 {
        let id = uuid::Uuid::new_v4();
        tx.execute("INSERT INTO acts VALUES (?, ?, '\"ok\"', ?)", rusqlite::params![id, id, now - (n as Ms % 89) * DAY]).unwrap();
    }
    tx.commit().unwrap();
}

fn at(threads: usize) -> PathBuf {
    root().join(format!("s{threads}"))
}

#[test]
#[ignore = "measures"]
fn a_seed() {
    for (threads, items) in sizes() {
        let began = Instant::now();
        let folder = at(threads);
        if folder.exists() {
            continue;
        }
        seed(&folder, threads, items);
        let size = std::fs::metadata(folder.join("nova.db")).unwrap().len();
        println!("SEED {threads} sessions, {items} items: {} MB in {:.1?}", size >> 20, began.elapsed());
    }
}

fn copy(from: &Path, to: &Path) {
    let done = std::process::Command::new("cp").args(["-r", "--"]).arg(from).arg(to).status().unwrap();
    assert!(done.success());
}

/// The files leave the memory of the system, as after the computer was off.
fn cold(folder: &Path) {
    for it in std::fs::read_dir(folder).unwrap().flatten().filter(|it| it.path().is_file()) {
        let of = format!("of={}", it.path().display());
        _ = std::process::Command::new("dd").args([&of, "oflag=nocache", "conv=notrunc,fdatasync", "count=0", "status=none"]).status();
    }
}

fn wall() -> u128 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_micros()
}

struct Run {
    laps: Vec<(u128, String)>,
    took: f64,
}

fn cpu(pid: u32) -> (f64, u64) {
    let it = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let all: Vec<&str> = it.rsplit(')').next().unwrap_or("").split_whitespace().collect();
    let ticks = |n: usize| all.get(n).and_then(|it| it.parse::<f64>().ok()).unwrap_or(0.0);
    let io = std::fs::read_to_string(format!("/proc/{pid}/io")).unwrap_or_default();
    let read = io.lines().find_map(|it| it.strip_prefix("rchar: ")).and_then(|it| it.parse().ok()).unwrap_or(0);
    ((ticks(11) + ticks(12)) / 100.0, read)
}

/// One start. With `watch` the window goes on for that long and renames a session all the time.
async fn run(folder: &Path, watch: Duration) -> Run {
    let log = folder.join("laps.txt");
    let mut program = std::process::Command::new(env!("CARGO_BIN_EXE_nova-host"));
    program.arg(folder).arg("--pretend").env("SHELL", "/bin/sh").env("NOVA_T", "1");
    program.stderr(std::fs::File::create(&log).unwrap());
    let (mut own, began) = (vec![], wall());
    let mut host = program.spawn().unwrap();
    let mut raw = Raw::open(folder).await;
    own.push((wall(), "WINDOW: welcome".into()));
    raw.say(&Up::Watch { since: None });
    let (mut rows, mut thing) = (0, None);
    loop {
        match raw.hear().await {
            Down::Rows { rows: some, .. } => {
                if rows == 0 {
                    own.push((wall(), "WINDOW: first rows".into()));
                }
                rows += some.len();
                thing = thing.or(some.iter().find_map(|it| match it {
                    Row::Thing(it) if it.is_thread() => Some(it.id),
                    _ => None,
                }));
            }
            Down::Freely(_) => break,
            _ => {}
        }
    }
    let took = (wall() - began) as f64 / 1e3;
    own.push((wall(), format!("WINDOW: whole list, {rows} rows")));
    let (start, mut acts) = (Instant::now(), vec![]);
    while start.elapsed() < watch {
        let id = ActId::new();
        let asked = Instant::now();
        raw.say(&Up::Do(Do { id, act: Act::Rename { id: thing.unwrap(), name: format!("Name {}", acts.len()) } }));
        while !matches!(raw.hear().await, Down::Done { id: it, .. } if it == id) {}
        acts.push((asked.elapsed().as_secs_f64() * 1e3, start.elapsed().as_secs_f64()));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let (busy, read) = cpu(host.id());
    if !acts.is_empty() {
        let worst = acts.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        let mut all: Vec<_> = acts.iter().map(|it| it.0).collect();
        all.sort_by(f64::total_cmp);
        println!(
            "  {} renames in {watch:?}: middle {:.1} ms, 99 of 100 {:.1}, worst {:.1} at {:.1} s. Engine: {busy:.2} s of a processor, read {} MB",
            all.len(), all[all.len() / 2], all[all.len() * 99 / 100], worst.0, worst.1, read >> 20
        );
    }
    _ = host.kill();
    host.wait().unwrap();
    let mut laps: Vec<(u128, String)> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter_map(|it| it.strip_prefix("LAP ")?.split_once(' '))
        .map(|(at, what)| (at.parse().unwrap(), what.to_owned()))
        .collect();
    laps.extend(own);
    laps.sort_by_key(|it| it.0);
    laps.iter_mut().for_each(|it| it.0 -= began.min(it.0));
    Run { laps, took }
}

fn show(name: &str, runs: &[Run]) {
    let middle = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        (all[all.len() / 2], all[0], all[all.len() - 1])
    };
    let (m, a, b) = middle(runs.iter().map(|it| it.took).collect());
    println!("== {name}: program to whole list {m:.1} ms ({a:.1} to {b:.1}), {} runs", runs.len());
    let first = &runs[runs.len() - 1];
    let mut before = 0.0;
    for (_, what) in &first.laps {
        let all: Vec<f64> =
            runs.iter().filter_map(|it| it.laps.iter().find(|it| it.1 == *what)).map(|it| it.0 as f64 / 1e3).collect();
        let (m, ..) = middle(all);
        println!("  {m:8.1} ms  +{:7.1}  {what}", m - before);
        before = m;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "measures"]
async fn b_first_minute_and_restarts() {
    for (threads, _) in sizes() {
        let folder = root().join(format!("w{threads}"));
        let none = Duration::ZERO;
        if !folder.exists() {
            copy(&at(threads), &folder);
            // The first start of a version that knows the Inbox and the library: both are filled.
            let one = run(&folder, Duration::from_secs(40)).await;
            show(&format!("{threads}, FIRST start ever of inbox and library"), &[one]);
        }
        let mut runs = vec![];
        for _ in 0..7 {
            runs.push(run(&folder, none).await);
        }
        show(&format!("{threads}, killed and started again"), &runs);
        let mut runs = vec![];
        for _ in 0..5 {
            cold(&folder);
            runs.push(run(&folder, none).await);
        }
        show(&format!("{threads}, the same with cold files"), &runs);
        let one = run(&folder, Duration::from_secs(8)).await;
        show(&format!("{threads}, first seconds of a usual start"), &[one]);
    }
}

/// Many at work when it died, and a big log.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "measures"]
async fn c_after_a_crash() {
    let (threads, _) = sizes()[sizes().len() / 2];
    for many in [1, 40, 400] {
        let mut runs = vec![];
        for _ in 0..5 {
            let folder = root().join("busy");
            _ = std::fs::remove_dir_all(&folder);
            copy(&root().join(format!("w{threads}")), &folder);
            let mut store = Store::open(&folder.join("nova.db")).unwrap();
            let all = store.rows(0).unwrap();
            let ids = all.iter().filter_map(|it| if let Row::Thing(it) = it { it.is_thread().then_some(it.id) } else { None });
            let ids: Vec<_> = ids.take(many).collect();
            store
                .write(Keep::Soon, |w| {
                    for id in &ids {
                        let (now, run) = (w.now, RunId(uuid::Uuid::now_v7()));
                        w.change_thing(*id, |it| it.mark = Mark::Working { work: Work::Think })?;
                        w.set_turn(*id, Some(&Turn { run, agent: "pretend".into(), at: now }))?;
                        w.add(*id, ItemId::new(), Some(run), Body::Words { text: "half a".into(), done: false })?;
                    }
                    Ok(())
                })
                .unwrap();
            drop(store);
            runs.push(run(&folder, Duration::ZERO).await);
        }
        show(&format!("{threads} sessions, {many} of them cut off"), &runs);
    }
    for mega in [4usize, 64, 1024] {
        let mut runs = vec![];
        for _ in 0..if mega > 100 { 3 } else { 5 } {
            let folder = root().join("busy");
            _ = std::fs::remove_dir_all(&folder);
            copy(&root().join(format!("w{threads}")), &folder);
            let db = rusqlite::Connection::open(folder.join("nova.db")).unwrap();
            db.execute_batch("PRAGMA wal_autocheckpoint = 0; PRAGMA synchronous = off;").unwrap();
            let wal = folder.join("nova.db-wal");
            while std::fs::metadata(&wal).map_or(0, |it| it.len()) < (mega as u64) << 20 {
                db.execute_batch("UPDATE items SET rev = rev + 1 WHERE key IN (SELECT key FROM items ORDER BY random() LIMIT 3000)").unwrap();
            }
            // As after a power cut: what lies there, without the index of the log and without an end.
            let after = root().join("cut");
            _ = std::fs::remove_dir_all(&after);
            copy(&folder, &after);
            _ = std::fs::remove_file(after.join("nova.db-shm"));
            cold(&after);
            runs.push(run(&after, Duration::ZERO).await);
        }
        show(&format!("{threads} sessions, a log of {mega} MB"), &runs);
    }
}

/// What the check before an update takes, and how long nobody else can write meanwhile.
#[test]
#[ignore = "measures"]
fn d_the_check_before_an_update() {
    for (threads, _) in sizes() {
        let folder = root().join(format!("w{threads}"));
        let file = folder.join("nova.db");
        for warm in [true, false] {
            let (mut took, mut waits) = (vec![], vec![]);
            for _ in 0..5 {
                if !warm {
                    cold(&folder);
                }
                let own = file.clone();
                let (stop, stopped) = std::sync::mpsc::channel::<()>();
                let writer = std::thread::spawn(move || {
                    let mut store = Store::open(&own).unwrap();
                    let mut worst = 0f64;
                    let mut failed = 0;
                    while stopped.try_recv().is_err() {
                        let began = Instant::now();
                        let id = uuid::Uuid::new_v4();
                        if store.write(Keep::Soon, |w| w.keep("measure", id, Some(&1))).is_err() {
                            failed += 1;
                        }
                        worst = worst.max(began.elapsed().as_secs_f64() * 1e3);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    (worst, failed)
                });
                std::thread::sleep(Duration::from_millis(100));
                let room = tempfile::tempdir_in(root()).unwrap();
                let began = Instant::now();
                Store::could_open(&file, room.path()).unwrap();
                took.push(began.elapsed().as_secs_f64() * 1e3);
                stop.send(()).unwrap();
                waits.push(writer.join().unwrap());
            }
            took.sort_by(f64::total_cmp);
            waits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let size = std::fs::metadata(&file).unwrap().len() >> 20;
            println!(
                "CHECK {threads} sessions, {size} MB, in memory {warm}: {:.0} ms ({:.0} to {:.0}); a writer waited {:.0} ms, {} writes failed",
                took[2], took[0], took[4], waits[2].0, waits.iter().map(|it| it.1).sum::<i32>()
            );
        }
    }
}

/// What the engine reads by itself after each start, one by one, on ten long sessions too.
#[test]
#[ignore = "measures"]
fn e_what_is_read_in_the_background() {
    let mut all = sizes();
    all.push((10, 300_000));
    for (threads, items) in all {
        let folder = at(threads);
        if !folder.exists() {
            seed(&folder, threads, items);
        }
        let store = Store::open(&folder.join("nova.db")).unwrap();
        let now = nova_store::now();
        let five = |what: &str, does: &dyn Fn() -> usize| {
            let mut took = vec![];
            let mut many = 0;
            for _ in 0..5 {
                let began = Instant::now();
                many = does();
                took.push(began.elapsed().as_secs_f64() * 1e3);
            }
            took.sort_by(f64::total_cmp);
            println!("READ {threads}/{items} {what}: {:.1} ms ({:.1} to {:.1}), gives {many}", took[2], took[0], took[4]);
        };
        let finder = store.finder().unwrap();
        for days in [1, 14, 400] {
            five(&format!("library of the last {days} days"), &|| {
                finder.made_since(now - days * DAY, ThingId::new()).unwrap().len()
            });
        }
        five("ends of an old file (once)", &|| finder.ends_left().unwrap().map_or(0, |it| it.len()));
        five("all things", &|| finder.things().unwrap().0.len());
        five("all rows", &|| store.rows(0).unwrap().len());
        let rows = store.rows(0).unwrap();
        five("all rows to JSON", &|| rows.iter().map(|it| serde_json::to_vec(it).unwrap().len()).sum());
    }
}
