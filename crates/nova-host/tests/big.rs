//! A person's work after years: 5,000 threads, one with 100,000 items. The limits here are far above what it takes, so
//! that a busy computer does not fail them. `cargo nextest run -p nova-host --release --no-capture big` prints the times.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use nova_store::{Keep, Store};
use std::{io::Write, path::Path, time::Instant};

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

/// One talk of so many rows.
pub fn talk_of(folder: &Path, rows: usize) -> ThingId {
    fill_with(folder, 1, rows, 1)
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
                    chosen: vec![],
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
            if threads == 1 {
                // Both equal and out-of-order dates must survive page boundaries.
                w.now = now - (n % 7) as Ms;
            }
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
    w.send(Up::Get { id: 3, get: Get::Older { thing, before: ITEMS as u64 / 2, count: 100, light: false } });
    w.until("older", |w| w.got.len() == 3).await;
    time.lap("100 items out of the middle", 500);

    // Each is on the disk before its answer, and that alone can take a tenth of a second on a busy computer. So a plain write
    // beside each says what of it is the disk. The middle ones count, as any can meet a moment of something else.
    let other = *w.things.keys().find(|t| **t != thing).unwrap();
    let mut plain = std::fs::File::create(folder.path().join("plain")).unwrap();
    let [mut acts, mut disk] = [const { Vec::new() }; 2];
    for _ in 0..50 {
        let began = Instant::now();
        w.ok(Act::Rename { id: other, name: "Another name".into() }).await;
        acts.push(began.elapsed().as_secs_f64() * 1000.0);
        let began = Instant::now();
        plain.write_all(&[7; 4096]).unwrap();
        plain.sync_data().unwrap();
        disk.push(began.elapsed().as_secs_f64() * 1000.0);
    }
    for all in [&mut acts, &mut disk] {
        all.sort_by(f64::total_cmp);
    }
    let (act, disk) = (acts[25], disk[25]);
    println!("an act, on the disk before its answer: {act:.1} ms, of a plain write {disk:.1} ms");
    assert!(act < disk * 4.0 + 50.0, "an act takes {act} ms and a plain write {disk} ms");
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

fn disk(at: &Path) -> u64 {
    disk_sample(|| disk_tree(at)).unwrap()
}

fn disk_sample(mut read: impl FnMut() -> std::io::Result<u64>) -> std::io::Result<u64> {
    // A host rename can invalidate an entry between enumeration and metadata.
    for _ in 0..3 {
        match read() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            result => return result,
        }
    }
    read()
}

fn disk_tree(at: &Path) -> std::io::Result<u64> {
    let mut size = 0;
    for entry in std::fs::read_dir(at)? {
        let path = entry?.path();
        // On Windows the size on a directory entry can be stale until the writer closes the file.
        let metadata = path.symlink_metadata()?;
        size += if metadata.is_dir() { disk_tree(&path)? } else { metadata.len() };
    }
    Ok(size)
}

/// All the items in one conversation. The host must preserve the order of simultaneous answers
/// across the boundaries between successive reads of the store.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_long_talk_keeps_every_message_in_its_inbox_in_order() {
    let count = std::env::var("NOVA_LONG_TALK").map_or(1_500, |s| s.parse::<usize>().unwrap());
    assert!(matches!(count, 1_500 | 100_000));
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    std::fs::write(at.join("seldom"), "").unwrap();
    let thing = fill_with(at, 1, count, 1);
    let began = Instant::now();
    let host = Engine::start(at);
    let (mut peak, mut samples) = (0u64, 0);
    let mut sample = || {
        let bytes = owned_bytes(host.pid()).unwrap_or_default();
        if bytes > 0 {
            peak = peak.max(bytes);
            samples += 1;
        }
        bytes
    };
    sample();
    let mut w = Window::open(at);
    {
        let arrive = w.until("the long thread and Nova", |w| w.things.len() == 2 && w.things.contains_key(&thing));
        tokio::pin!(arrive);
        loop {
            tokio::select! {
                _ = &mut arrive => break,
                _ = tokio::time::sleep(std::time::Duration::from_millis(25)) => { sample(); }
            }
        }
    }
    let read = |name: &str| {
        rusqlite::Connection::open_with_flags(at.join(name), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
    };
    let inbox = read("brain.db");
    let mut during = 0;
    loop {
        let bytes = sample();
        let n =
            inbox.query_row("SELECT count(*) FROM entries WHERE feed='agents'", [], |r| r.get::<_, usize>(0)).unwrap();
        if n == count / 2 {
            break;
        }
        assert_eq!(n, 0, "the change must commit as one talk");
        during += usize::from(bytes > 0);
        assert!(began.elapsed().as_secs() < 240);
        w.wait(25).await;
    }
    assert!(peak > 0 && samples > 0, "the host was never measured");
    if count == 100_000 {
        assert!(during >= 2, "missed the import");
    }
    println!("samples before commit with a visible list: {during}");
    println!(
        "long_talk items={count} messages={} indexed_ms={} peak_bytes={peak} samples={samples} disk={}",
        count / 2,
        began.elapsed().as_millis(),
        disk(at)
    );
    // The host adds Nova as a second, empty thread. The feed cursor covers both, even if the
    // last message committed before the transaction that advanced past the empty thread.
    let latest = w.things.values().filter(|it| it.is_thread() && !it.inside).map(|it| it.touched).max().unwrap();
    let cursor = loop {
        let value: String = inbox.query_row("SELECT cursor FROM feeds WHERE key='agents'", [], |r| r.get(0)).unwrap();
        if value == latest.to_string() || began.elapsed().as_secs() >= 240 {
            break value;
        }
        assert_eq!(value, w.things[&thing].touched.to_string(), "unexpected intermediate cursor");
        w.wait(25).await;
    };
    assert_eq!(cursor, latest.to_string());
    let store = read("nova.db");
    let mut history = store
        .prepare(
            "SELECT json FROM items WHERE key > ((SELECT key FROM rows WHERE id = ?1) << 32)
             AND key < (((SELECT key FROM rows WHERE id = ?1)+1) << 32)
             ORDER BY json_extract(json, '$.at'), key DESC",
        )
        .unwrap();
    let mut source = history.query([thing.0]).unwrap();
    let mut copied = inbox
        .prepare(
            "SELECT e.ext, e.at, e.mine, e.text, t.ext, t.thing, t.title, p.handle, t.space, p.name
             FROM entries e JOIN talks t ON e.talk=t.id LEFT JOIN people p ON p.id=e.person
             WHERE e.feed='agents' ORDER BY e.id",
        )
        .unwrap();
    let mut entries = copied.query([]).unwrap();
    let mut seen = 0;
    while let Some(row) = source.next().unwrap() {
        let item: Item = serde_json::from_str(&row.get::<_, String>(0).unwrap()).unwrap();
        let (mine, text) = match item.body {
            Body::Said(said) => (true, said.text),
            Body::Words { text, done: true } => (false, text),
            Body::Call(_) => continue,
            _ => panic!("unexpected item"),
        };
        let entry = entries.next().unwrap().unwrap();
        let value = |i: usize| entry.get::<_, String>(i).unwrap();
        assert_eq!(value(0), item.id.to_string(), "at entry {seen}");
        assert_eq!(entry.get::<_, i64>(1).unwrap(), item.at);
        assert_eq!(entry.get::<_, bool>(2).unwrap(), mine);
        assert_eq!(value(3), text);
        assert_eq!(value(4), thing.to_string());
        assert_eq!(value(5), thing.to_string());
        assert_eq!(value(6), "Thread 0 about the river");
        assert_eq!(entry.get::<_, Option<String>>(7).unwrap(), (!mine).then(|| format!("session {thing}")));
        assert_eq!(value(8), w.things[&thing].workspace.to_string());
        assert_eq!(entry.get::<_, Option<String>>(9).unwrap(), (!mine).then(|| value(6)));
        seen += 1;
    }
    assert_eq!(seen, count / 2);
    assert!(entries.next().unwrap().is_none());
    let hits = |query| {
        inbox
            .query_row(
                "SELECT count(*) FROM words JOIN entries e ON e.id=words.rowid
         WHERE words MATCH ? AND e.feed='agents'",
                [query],
                |r| r.get::<_, usize>(0),
            )
            .unwrap()
    };
    assert_eq!(hits("title:river"), seen);
    assert_eq!(hits("text:needle"), 1);
    assert_eq!(hits("text:absentword"), 0);
    let found: bool = inbox.query_row(
        "SELECT e.text LIKE '% needle' FROM words JOIN entries e ON e.id=words.rowid WHERE words MATCH 'text:needle'",
        [], |r| r.get(0)).unwrap();
    assert!(found);
}

// Anonymous resident memory of this test's host only. The Windows run measures its private working set.
#[cfg(target_os = "linux")]
fn owned_bytes(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let field = status.lines().find_map(|s| s.strip_prefix("RssAnon:")).unwrap();
    Some(field.split_whitespace().next().unwrap().parse::<u64>().unwrap() * 1024)
}

#[cfg(not(target_os = "linux"))]
fn owned_bytes(pid: u32) -> Option<u64> {
    nova_host::takes::programs().into_iter().find(|p| p.id == pid).map(|p| p.bytes)
}
