//! Measurements only.
#![allow(clippy::unwrap_used, clippy::print_stdout, unused_must_use, clippy::cast_precision_loss)]
use nova_model::health::Tokens;
use nova_store::{logs::{Answer, Logs, Place}, now};
use std::{fs, path::Path, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}}, time::{Duration, Instant}};

const DAY: i64 = 24 * 3_600_000;
pub fn fill(logs: &mut Logs, many: usize, grok: bool) {
    let sessions = many.div_ceil(85);
    for part in 0..sessions {
        let names: Vec<_> = (0..85).map(|n| format!("m{part}-{n}")).collect();
        let session = format!("s{part}");
        let at = now() - (part as i64 * 80 * DAY / sessions as i64);
        let who = if part % 4 == 3 { "codex" } else if grok && part % 10 == 0 { "grok" } else { "claude" };
        let all = names.iter().enumerate().map(|(n, name)| Answer { name, session: &session, model: "opus", maybe: Some(false), at: at - n as i64 * 9_000,
            tokens: Tokens { input: 5 + n as u64, wrote: 9, cached: 77_000, ..Tokens::default() }, twice: who == "grok", ..Answer::default() });
        logs.read(who, &session, &Place::default(), all).unwrap();
    }
}
fn wrote() -> u64 { fs::read_to_string("/proc/self/io").unwrap().lines().find_map(|l| l.strip_prefix("wchar:")).unwrap().trim().parse().unwrap() }
/// The largest that all open files without a name were together, while this ran.
fn peak<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let (end, most) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
    let (e, m) = (end.clone(), most.clone());
    let looks = std::thread::spawn(move || while !e.load(Relaxed) {
        let all = fs::read_dir("/proc/self/fd").unwrap().flatten().filter(|it| fs::read_link(it.path()).is_ok_and(|it| it.to_string_lossy().contains("(deleted)")));
        m.fetch_max(all.filter_map(|it| Some(fs::metadata(it.path()).ok()?.len())).sum(), Relaxed);
        std::thread::sleep(Duration::from_micros(200));
    });
    let it = f();
    end.store(true, Relaxed);
    looks.join().unwrap();
    (it, most.load(Relaxed))
}
fn times(name: &str, n: usize, mut f: impl FnMut(usize)) {
    let mut all: Vec<_> = (0..n).map(|n| { let t = Instant::now(); f(n); t.elapsed().as_secs_f64() * 1e3 }).collect();
    all.sort_by(f64::total_cmp);
    let (w, ((), p)) = (wrote(), peak(|| f(n)));
    println!("  {name:<44} {:>8.2} ms ({:.2} to {:.2}, n={n}); once more: {} KB written, temporary {} KB", all[all.len() / 2], all[0], all[all.len() - 1], (wrote() - w) / 1000, p / 1000);
}
fn sizes(folder: &Path) -> String {
    ["logs.db", "logs.db-wal"].map(|it| format!("{it} {} KB", fs::metadata(folder.join(it)).map_or(0, |it| it.len()) / 1000)).join(", ")
}
const INDEX: &str = "CREATE INDEX IF NOT EXISTS by_talk ON answers(talk, at)";

/// What an index costs that everybody has.
#[test]
#[ignore = "a measurement"]
fn index() {
    for many in [170_000usize, 500_000] {
        println!("INDEX {many} answers");
        for with in [false, true, false, true] {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("logs.db");
            let mut logs = Logs::open(&file).unwrap();
            if with { rusqlite::Connection::open(&file).unwrap().execute_batch(INDEX).unwrap(); }
            let (t, w) = (Instant::now(), wrote());
            fill(&mut logs, many, false);
            println!("  with an index: {with}: all written in {:.2} s, {} MB by calls, {}", t.elapsed().as_secs_f64(), (wrote() - w) / 1_000_000, sizes(folder.path()));
            let mut one = |n: usize| {
                let name = format!("new {n}");
                logs.read("claude", "s0", &Place::default(), [Answer { name: &name, session: "s0", model: "opus", maybe: Some(false), at: now(), tokens: Tokens { input: 5, ..Tokens::default() }, ..Answer::default() }].into_iter()).unwrap();
            };
            times("one new answer", 200, &mut one);
            drop(logs);
            if !with {
                let db = rusqlite::Connection::open(&file).unwrap();
                let w = wrote();
                let t = Instant::now();
                let ((), p) = peak(|| db.execute_batch(INDEX).unwrap());
                println!("  made afterwards: {:.0} ms, {} KB by calls, temporary {} KB, {}", t.elapsed().as_secs_f64() * 1e3, (wrote() - w) / 1000, p / 1000, sizes(folder.path()));
            }
        }
    }
}

/// The parts that a question and a piece of Grok have in the store.
#[test]
#[ignore = "a measurement"]
fn parts() {
    for many in [20_000usize, 170_000, 500_000] {
        let folder = tempfile::tempdir().unwrap();
        let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
        fill(&mut logs, many, true);
        logs.whole("claude", now(), 30 * DAY).unwrap();
        println!("PARTS {many} answers, a tenth of the sessions are of Grok; {}", sizes(folder.path()));
        let since = now() - 90 * DAY;
        times("begins, before any turn of Grok", 5, |_| assert_eq!(logs.begins(since).unwrap().len(), 1));
        let mut one = |n: usize| {
            let name = format!("turn {n}");
            logs.read("grok", "one", &Place::default(), [Answer { name: &name, session: "s0", model: "opus", maybe: Some(false), at: now(), tokens: Tokens { input: 500 + n as u64, ..Tokens::default() }, twice: true, ..Answer::default() }].into_iter()).unwrap();
        };
        times("the first turn of Grok", 1, &mut one);
        times("one more turn of Grok", 7, |n| one(n + 10));
        times("begins, after that", 5, |_| assert_eq!(logs.begins(since).unwrap().len(), 1));
        println!("  {}", sizes(folder.path()));
    }
}

fn turn(logs: &mut Logs, n: usize) -> nova_store::Result<()> {
    let name = format!("turn {n}");
    logs.read("grok", "one", &Place::default(), [Answer { name: &name, session: "s0", model: "opus", maybe: Some(false), at: now(), tokens: Tokens { input: 500 + n as u64, ..Tokens::default() }, twice: true, ..Answer::default() }].into_iter())
}
fn state(file: &Path) -> (i64, i64, String) {
    let db = rusqlite::Connection::open(file).unwrap();
    let one = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    (one("SELECT count(*) FROM answers"), one("SELECT count(*) FROM sqlite_master WHERE name = 'answers_by_talk'"), db.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap())
}

/// Only what `cut` begins.
#[test]
#[ignore = "a measurement"]
fn child() {
    let Ok(file) = std::env::var("NOVA_FILE") else { return };
    turn(&mut Logs::open(Path::new(&file)).unwrap(), 1).unwrap();
}

/// The power goes while the index is made.
#[test]
#[ignore = "a measurement"]
fn cut() {
    let folder = tempfile::tempdir().unwrap();
    let whole = folder.path().join("whole.db");
    fill(&mut Logs::open(&whole).unwrap(), 170_000, true);
    rusqlite::Connection::open(&whole).unwrap().execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    let (many, _, _) = state(&whole);
    let mut seen = std::collections::BTreeMap::new();
    for round in 0..40u64 {
        let place = tempfile::tempdir().unwrap();
        let file = place.path().join("logs.db");
        fs::copy(&whole, &file).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap()).args(["child", "--exact", "--ignored"]).env("NOVA_FILE", &file).stdout(std::process::Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(round * 5));
        child.kill();
        child.wait();
        let (is, index, well) = state(&file);
        assert!(well == "ok" && (is == many || is == many + 1), "{round}: {is} {well}");
        *seen.entry((index, is - many)).or_insert(0) += 1;
        turn(&mut Logs::open(&file).unwrap(), 2).unwrap();
        let after = state(&file);
        assert_eq!((after.0, after.1, &*after.2), (is + 1, 1, "ok"));
    }
    println!("CUT 40 times; (index there, the turn there): how often {seen:?}; each file whole, and the next turn went in");
}

/// Room for the answers and not for an index. `NOVA_SMALL` is a disk of 12 MB.
#[test]
#[ignore = "a measurement"]
fn small() {
    let Ok(at) = std::env::var("NOVA_SMALL") else { return };
    let file = Path::new(&at).join("logs.db");
    let mut logs = Logs::open(&file).unwrap();
    fill(&mut logs, 50_000, true);
    let left = |what: &str| println!("SMALL {what}: {:?}, {}", state(&file), sizes(Path::new(&at)));
    left("before");
    // All but so much is taken by somebody else.
    for room in [0, 100_000, 1_000_000, 6_000_000] {
        fs::remove_file(Path::new(&at).join("others"));
        rusqlite::Connection::open(&file).unwrap().execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        let free = { let mut n = 0u64; let mut f = fs::File::create(Path::new(&at).join("others")).unwrap(); while std::io::Write::write_all(&mut f, &[0; 4096]).is_ok() { n += 4096 } n };
        fs::OpenOptions::new().write(true).open(Path::new(&at).join("others")).unwrap().set_len(free.saturating_sub(room)).unwrap();
        let t = Instant::now();
        println!("  room for {room} bytes: a turn of Grok: {:?} in {:.0} ms, then begins: {:?}", turn(&mut logs, 1_000 + room as usize).map_err(|e| e.to_string()), t.elapsed().as_secs_f64() * 1e3, logs.begins(0).map_err(|e| e.to_string()));
        left("after");
    }
}
