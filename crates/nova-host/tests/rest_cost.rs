//! Measurements only: what the engine does by itself, and what reading the logs of the agents costs.
//! `cargo test --release -p nova-host --features nova-host/pretend --test all -- rest_cost:: --ignored --nocapture --test-threads=1`
#![allow(clippy::unwrap_used, clippy::print_stdout, unused_must_use, clippy::cast_precision_loss)]
use crate::house::{Seat, here};
use nova_agents::{Agent, Claude, Codex, process::Home};
use nova_host::{Limits, Options, Within};
use nova_model::{health::Logged, terminal::{Size, TerminalUp}, *};
use nova_store::{Keep, Store, logs::{Answer, Logs, Place}, now};
use std::{fs::{self, OpenOptions}, io::Write, path::Path, sync::Arc, time::{Duration, Instant}};

/// CPU in ms, bytes read and written by calls, voluntary wakeups of all threads.
#[derive(Clone, Copy, Debug)]
struct Use { cpu: f64, read: u64, wrote: u64, wakes: u64 }
fn uses() -> Use {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) };
    let io = fs::read_to_string("/proc/self/io").unwrap();
    let of = |k: &str| io.lines().find_map(|l| l.strip_prefix(k)).unwrap().trim().parse().unwrap();
    // Of all threads, also those that ended.
    let mut all: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut all) };
    let wakes = all.ru_nvcsw as u64;
    Use { cpu: t.tv_sec as f64 * 1e3 + t.tv_nsec as f64 / 1e6, read: of("rchar:"), wrote: of("wchar:"), wakes }
}
fn since(a: Use) -> Use {
    let b = uses();
    Use { cpu: b.cpu - a.cpu, read: b.read - a.read, wrote: b.wrote - a.wrote, wakes: b.wakes.saturating_sub(a.wakes) }
}
fn mid(name: &str, mut all: Vec<f64>) {
    all.sort_by(f64::total_cmp);
    println!("  {name:<44} middle {:>9.2} ms  ({:.2} to {:.2}, n={})", all[all.len() / 2], all[0], all[all.len() - 1], all.len());
}
fn times(name: &str, mut f: impl FnMut()) {
    mid(name, (0..5).map(|_| { let t = Instant::now(); f(); t.elapsed().as_secs_f64() * 1e3 }).collect());
}
fn starts(folder: &Path, agents: Vec<Arc<dyn Agent>>, limits: Limits) -> Within {
    Within::new(Options { folder: folder.into(), name: "The computer".into(), agents, limits, tools: None, outside: vec![], keys: None }, None)
}
fn when(ms: i64) -> String { chrono::DateTime::from_timestamp_millis(ms).unwrap().to_rfc3339_opts(chrono::SecondsFormat::Millis, true) }

/// About 12 KB for each answer: a tool's words, and the answer in two lines.
fn claude(to: &mut impl Write, session: usize, n: usize, at: i64, pad: &str) {
    let w = when(at);
    writeln!(to, r#"{{"type":"user","sessionId":"s{session}","timestamp":"{w}","message":{{"role":"user","content":[{{"type":"tool_result","content":"{pad}{pad}{pad}{pad}"}}]}}}}"#);
    for out in [1, 40 + n % 900] {
        writeln!(to, r#"{{"parentUuid":"x","type":"assistant","sessionId":"s{session}","requestId":"r{session}-{n}","timestamp":"{w}","message":{{"id":"m{session}-{n}","role":"assistant","model":"claude-opus-4","content":[{{"type":"text","text":"{pad}"}}],"usage":{{"input_tokens":3,"cache_creation_input_tokens":{},"cache_read_input_tokens":77000,"output_tokens":{out}}}}}}}"#, 100 + n % 777);
    }
}
fn codex(to: &mut impl Write, n: usize, at: i64, pad: &str) {
    let w = when(at);
    writeln!(to, r#"{{"timestamp":"{w}","type":"response_item","payload":{{"type":"function_call_output","output":"{pad}{pad}{pad}{pad}{pad}"}}}}"#);
    writeln!(to, r#"{{"timestamp":"{w}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{},"cached_input_tokens":{},"output_tokens":{}}},"last_token_usage":{{"input_tokens":900,"cached_input_tokens":500,"output_tokens":30}}}}}}}}"#, 900 * n, 500 * n, 30 * n);
}
/// Files of about a megabyte.
fn makes(home: &Path, mb: usize) {
    let pad = "Some words that a tool said. ".repeat(68);
    let day = 24 * 3_600_000i64;
    for f in 0..mb {
        let at = now() - (f as i64 * 80 * day / mb as i64) - 3_600_000;
        let place = if f % 4 == 3 { home.join(format!("codex/sessions/2026/12/{}", f % 28)) } else { home.join(format!("claude/projects/p{}", f % 40)) };
        fs::create_dir_all(&place).unwrap();
        let file = place.join(if f % 4 == 3 { format!("rollout-{f}.jsonl") } else { format!("s{f}.jsonl") });
        let mut to = std::io::BufWriter::new(fs::File::create(&file).unwrap());
        if f % 4 == 3 {
            writeln!(to, r#"{{"timestamp":"{}","type":"session_meta","payload":{{"id":"c{f}","originator":"codex_cli_rs"}}}}"#, when(at));
            writeln!(to, r#"{{"timestamp":"{}","type":"turn_context","payload":{{"model":"gpt-5"}}}}"#, when(at));
        }
        for n in 1..=85 { if f % 4 == 3 { codex(&mut to, n, at + n as i64 * 9_000, &pad) } else { claude(&mut to, f, n, at + n as i64 * 9_000, &pad) } }
    }
}
async fn once(w: &mut Seat, id: u64) -> Logged {
    w.up(&Up::Get { id, get: Get::Logged { since: now() - 90 * 24 * 3_600_000 } });
    loop {
        if let Down::Got { id: of, got } = w.ear.next::<Down>().await.unwrap() && of == id {
            let Got::Logged(it) = got.unwrap() else { panic!() };
            return it;
        }
    }
}
fn agents(home: &Path) -> Vec<Arc<dyn Agent>> {
    vec![Claude::new("/nowhere/claude").at(&home.join("claude")).unwrap(),
        Arc::new(Codex { program: "/nowhere/codex".into(), home: Some(Home { word: "CODEX_HOME", folder: home.join("codex"), not: &[] }) })]
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn a_logs() {
    let sizes = std::env::var("NOVA_MB").unwrap_or("100,2000".into());
    for mb in sizes.split(',').map(|it| it.parse::<usize>().unwrap()) {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("made up");
        makes(&home, mb);
        println!("LOGS {mb} MB in {mb} files");
        let quiet = || Limits { logs: Duration::from_secs(9_999), mail: Duration::from_secs(9_999), ..Limits::default() };
        let host = starts(folder.path(), agents(&home), quiet());
        let mut w = here(folder.path()).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let (a, t, mut asks) = (uses(), Instant::now(), 0);
        while once(&mut w, 1).await.read < 100 { asks += 1; }
        println!("  first time: {asks}+1 questions, {:.2} s, {:?}", t.elapsed().as_secs_f64(), since(a));
        let db = folder.path().join("logs.db");
        println!("  logs.db {} KB", fs::metadata(&db).unwrap().len() / 1000);
        for what in ["nothing new", "one line more"] {
            let mut all = vec![];
            let mut last = uses();
            for n in 0..7 {
                if what != "nothing new" {
                    let mut to = OpenOptions::new().append(true).open(home.join("claude/projects/p0/s0.jsonl")).unwrap();
                    claude(&mut to, 0, 1000 + n, now(), "words");
                }
                last = uses();
                let t = Instant::now();
                once(&mut w, 2 + n as u64).await;
                all.push(t.elapsed().as_secs_f64() * 1e3);
                last = since(last);
            }
            mid(what, all);
            println!("    the last of them {last:?}");
        }
        drop(w); drop(host);
        tokio::time::sleep(Duration::from_secs(1)).await;
        let a = uses();
        let host = starts(folder.path(), agents(&home), quiet());
        let mut w = here(folder.path()).await;
        let t = Instant::now();
        let read = once(&mut w, 50).await.read;
        println!("  after a restart: read {read}, {:.1} ms, {:?}", t.elapsed().as_secs_f64() * 1e3, since(a));
        drop(w); drop(host);
        tokio::time::sleep(Duration::from_secs(1)).await;
        // The parts of a question.
        let logs = Logs::open(&db).unwrap();
        times("part: open", || drop(Logs::open(&db).unwrap()));
        times("part: places", || drop(logs.places().unwrap()));
        times("part: used", || drop(logs.used(now() - 90 * 24 * 3_600_000, 0, &|_, _| None).unwrap()));
        times("part: begins", || drop(logs.begins(now() - 90 * 24 * 3_600_000).unwrap()));
        fn walk(p: &Path) { for it in fs::read_dir(p).unwrap().flatten() { if it.file_type().unwrap().is_dir() { walk(&it.path()) } else { _ = it.metadata(); } } }
        times("part: walk", || walk(&home));
        // While nobody looks, every second and not every ten minutes.
        drop(logs);
        let host = starts(folder.path(), agents(&home), Limits { logs: Duration::from_millis(750), calm: |_| true, mail: Duration::from_secs(9_999), ..Limits::default() });
        tokio::time::sleep(Duration::from_secs(3)).await;
        let a = uses();
        tokio::time::sleep(Duration::from_secs(10)).await;
        println!("  ten rounds while nobody looks: {:?}", since(a));
        drop(host);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// A small file of Grok, in an account where so many answers are known.
#[test]
#[ignore = "a measurement"]
fn b_grok() {
    for many in [2_000usize, 20_000, 200_000, 500_000] {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("logs.db");
        let mut logs = Logs::open(&file).unwrap();
        for part in 0..many.div_ceil(100) {
            let names: Vec<_> = (0..100).map(|n| format!("m{part}-{n}")).collect();
            let session = format!("s{part}");
            let all = names.iter().map(|name| Answer { name, session: &session, model: "opus", maybe: Some(false), at: now() - part as i64 * 1000,
                tokens: health::Tokens { input: 5, wrote: 9, ..Default::default() }, ..Answer::default() });
            logs.read("claude", &session, &Place::default(), all).unwrap();
        }
        println!("GROK beside {many} answers");
        let mut turn = |logs: &mut Logs, what: &str, session: &str, n: usize| {
            let name = format!("{session} {what} {n}");
            let it = Answer { name: &name, session, model: "grok-4", maybe: Some(false), at: now() - n as i64 * 90_000, twice: true,
                tokens: health::Tokens { input: 7 + n as u64, wrote: 9, ..Default::default() }, ..Answer::default() };
            logs.read("grok", &format!("{session}{what}"), &Place::default(), [it].into_iter()).unwrap();
        };
        turn(&mut logs, "first", "g", 0);
        let mut n = 0;
        times("one turn more of a session that is known", || { n += 1; turn(&mut logs, "lines", "g", n) });
        drop(logs);
        rusqlite::Connection::open(&file).unwrap().execute_batch("CREATE INDEX by_talk ON answers(talk); ").unwrap();
        let mut logs = Logs::open(&file).unwrap();
        times("the same with an index by talk", || { n += 1; turn(&mut logs, "lines", "g", n) });
    }
}

fn fill(folder: &Path, threads: usize) {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let workspace = WorkspaceId::new();
    let text = "The river runs by the garden and the engine is quiet now. ".repeat(4);
    store.write(Keep::Soon, |w| {
        let at = w.now;
        w.put_workspace(Workspace { id: workspace, rev: 0, name: "Work".into(), folder: None, closed: false, made: at, skills_off: vec![] })
    }).unwrap();
    let all: Vec<_> = (0..threads).collect();
    for part in all.chunks(500) {
        store.write(Keep::Soon, |w| {
            for n in part {
                let id = ThingId::new();
                let at = w.now - *n as i64 * 60_000;
                w.put_thing(Thing { line: text[..100].into(), mark: Mark::Seen, settled: n % 3 == 0, ..Thing::new(id, workspace, Kind::Thread { pick: None }, format!("Thread {n}"), at) })?;
                for _ in 0..5 { w.add(id, ItemId::new(), None, Body::Words { text: text.clone(), done: true })?; }
                w.change_thing(id, |it| it.touched = at)?;
            }
            Ok(())
        }).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn c_rest() {
    for threads in [100usize, 2_000, 20_000] {
        let folder = tempfile::tempdir().unwrap();
        fill(folder.path(), threads);
        for (what, mail) in [("as people have it", None), ("a round of the inbox each second", Some(1))] {
            let mut limits = Limits::default();
            if let Some(s) = mail { limits.mail = Duration::from_secs(s) }
            let host = starts(folder.path(), vec![], limits);
            let mut w = here(folder.path()).await;
            // Until the first look at all of them is over.
            let mut before = uses();
            loop {
                _ = tokio::time::timeout(Duration::from_millis(2_500), async { loop { _ = w.ear.next::<Down>().await } }).await;
                let is = since(before);
                before = uses();
                if is.cpu < 200.0 || mail.is_some() { break }
            }
            let a = uses();
            _ = tokio::time::timeout(Duration::from_secs(20), async { loop { _ = w.ear.next::<Down>().await } }).await;
            println!("REST {threads} sessions, {what}, 20 s: {:?}", since(a));
            drop(w); drop(host);
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let finder = Store::open(&folder.path().join("nova.db")).unwrap().finder().unwrap();
        times("part: all rows of the list", || drop(finder.things().unwrap()));
        times("part: sessions", || drop(finder.sessions().unwrap()));
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn d_programs() {
    println!("PROGRAMS {}", fs::read_dir("/proc").unwrap().flatten().filter(|it| it.file_name().to_string_lossy().parse::<u32>().is_ok()).count());
    times("part: look at all programs", || drop(nova_agents::runs::all()));
    let folder = tempfile::tempdir().unwrap();
    let host = starts(folder.path(), vec![], Limits::default());
    let mut w = here(folder.path()).await;
    let (space, id) = (WorkspaceId::new(), ThingId::new());
    w.does(Act::MakeWorkspace { id: space, name: "Shop".into(), folder: Some(folder.path().display().to_string()) }).await;
    let rest = async |w: &mut Seat| { _ = tokio::time::timeout(Duration::from_secs(15), async { loop { _ = w.ear.next::<Down>().await } }).await; };
    rest(&mut w).await;
    let a = uses();
    rest(&mut w).await;
    println!("  no terminal, 15 s: {:?}", since(a));
    w.does(Act::Make { id, workspace: space, kind: Kind::Terminal { shell: Some("/bin/sh".into()) }, name: None }).await;
    w.up(&Up::Terminal { thing: id, up: TerminalUp::Open { size: Size { cols: 80, rows: 24 }, front: true, pen: None } });
    rest(&mut w).await;
    let a = uses();
    rest(&mut w).await;
    println!("  one terminal that rests, 15 s: {:?}", since(a));
    drop(host);
}

/// What one call reads and writes, beside its time.
fn bytes(name: &str, mut f: impl FnMut()) {
    let a = uses();
    f();
    let it = since(a);
    println!("    {name}: once {:.1} ms of CPU, {} KB read, {} KB written by calls", it.cpu, it.read / 1000, it.wrote / 1000);
}
const BEGINS: &str = "SELECT agent, since FROM (SELECT whole.agent, CASE WHEN until >= since THEN min(since, max(looked, first)) ELSE since END AS since
     FROM whole LEFT JOIN told ON told.agent = whole.agent) AS known WHERE since > ? AND EXISTS
     (SELECT 1 FROM answers JOIN talks ON talks.id = talk WHERE talks.agent = known.agent AND at < known.since)";
/// The same words, but nothing is built for them: all answers are gone through once for each agent.
const PLAIN: &str = "SELECT agent, since FROM (SELECT whole.agent, CASE WHEN until >= since THEN min(since, max(looked, first)) ELSE since END AS since
     FROM whole LEFT JOIN told ON told.agent = whole.agent) AS known WHERE since > ? AND EXISTS
     (SELECT 1 FROM answers WHERE at < known.since AND talk IN (SELECT id FROM talks WHERE talks.agent = known.agent))";

/// The parts of a question of the usage page, by how many answers are known.
#[test]
#[ignore = "a measurement"]
fn e_usage() {
    for many in [10_000usize, 50_000, 170_000, 500_000] {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("logs.db");
        let mut logs = Logs::open(&file).unwrap();
        let day = 24 * 3_600_000i64;
        let sessions = many.div_ceil(85);
        for part in 0..sessions {
            let names: Vec<_> = (0..85).map(|n| format!("m{part}-{n}")).collect();
            let session = format!("s{part}");
            let at = now() - (part as i64 * 80 * day / sessions as i64);
            let all = names.iter().enumerate().map(|(n, name)| Answer { name, session: &session, model: "opus", maybe: Some(false), at: at - n as i64 * 9_000,
                tokens: health::Tokens { input: 5, wrote: 9, cached: 77_000, ..Default::default() }, ..Answer::default() });
            logs.read(if part % 4 == 3 { "codex" } else { "claude" }, &session, &Place::default(), all).unwrap();
        }
        let ago = now() - 90 * day;
        for (agent, keeps) in [("claude", 30), ("codex", 85)] { logs.whole(agent, now(), keeps * day).unwrap(); }
        println!("USAGE {many} answers");
        times("used", || drop(logs.used(ago, 0, &|_, _| None).unwrap()));
        times("begins, as it is", || drop(logs.begins(ago).unwrap()));
        bytes("begins", || println!("    says {}", logs.begins(ago).unwrap().len()));
        let db = rusqlite::Connection::open(&file).unwrap();
        let asks = |sql: &str| db.prepare_cached(sql).unwrap().query_map([ago], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).unwrap().map(Result::unwrap).collect::<Vec<_>>();
        for (what, sql) in [("as it is", BEGINS), ("plain", PLAIN)] {
            let plan: Vec<String> = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap().query_map([ago], |r| r.get(3)).unwrap().map(Result::unwrap).collect();
            println!("    {what}: {}", plan.join(" | "));
        }
        assert_eq!(asks(BEGINS), asks(PLAIN));
        times("begins, plain", || drop(asks(PLAIN)));
        bytes("begins, plain", || drop(asks(PLAIN)));
        // Added up by quarter of an hour, as `used` does it.
        db.execute_batch("CREATE TABLE sums (talk, quarter, tokens, cached, input, kept, hour, wrote, thought, PRIMARY KEY (quarter, talk)) WITHOUT ROWID;
            INSERT INTO sums SELECT talk, at / 900000, sum(tokens), sum(cached), sum(input), sum(kept), sum(hour), sum(wrote), sum(thought) FROM answers GROUP BY 2, 1;").unwrap();
        let rows: i64 = db.query_row("SELECT count(*) FROM sums", [], |r| r.get(0)).unwrap();
        println!("    {rows} sums");
        times("read all sums instead", || {
            let mut all = db.prepare_cached("SELECT * FROM sums").unwrap();
            let all = all.query_map([], |r| (0..9).map(|n| r.get::<_, i64>(n)).sum::<rusqlite::Result<i64>>()).unwrap();
            assert!(all.map(Result::unwrap).count() as i64 == rows);
        });
        times("read the talks", || {
            let mut all = db.prepare_cached("SELECT id, agent, model, nova, maybe, gone, session, thing FROM talks").unwrap();
            let all = all.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(6)?))).unwrap();
            assert!(all.map(Result::unwrap).collect::<Vec<_>>().len() == sessions);
        });
        db.execute_batch("DROP TABLE sums").unwrap();
        let size = |db: &rusqlite::Connection| db.query_row("SELECT page_count * page_size / 1000 FROM pragma_page_count, pragma_page_size", [], |r| r.get::<_, i64>(0)).unwrap();
        let (t, was) = (Instant::now(), size(&db));
        db.execute_batch("CREATE INDEX by_talk ON answers(talk, at)").unwrap();
        println!("    an index by talk and time: made in {:.0} ms, {was} KB grow to {} KB", t.elapsed().as_secs_f64() * 1e3, size(&db));
        times("begins, as it is, with that index", || drop(asks(BEGINS)));
        assert_eq!(asks(BEGINS), asks(PLAIN));
    }
}

/// What turns used, as the usage page asks it together with the logs.
#[test]
#[ignore = "a measurement"]
fn f_spent() {
    for turns in [1_000usize, 10_000, 50_000] {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let workspace = WorkspaceId::new();
        for part in 0..turns / 50 {
            store.write(Keep::Soon, |w| {
                let id = ThingId::new();
                w.put_thing(Thing::new(id, workspace, Kind::Thread { pick: None }, format!("Thread {part}"), w.now))?;
                for _ in 0..50 {
                    let spent = Spent { input: Some(900), output: Some(80), cached: Some(50_000), dollars: Some(0.02), ..Spent::default() };
                    w.add(id, ItemId::new(), None, Body::Ended(Ended { spent: Some(spent), agent: "claude".into(), model: Some("opus".into()), ..Ended::default() }))?;
                }
                Ok(())
            }).unwrap();
        }
        let finder = store.finder().unwrap();
        assert!(!finder.spent(0, &|_, _| None).unwrap().is_empty());
        println!("SPENT {turns} turns");
        times("spent", || drop(finder.spent(0, &|_, _| None).unwrap()));
    }
}

/// How long somebody waits for the engine who asks a tiny thing again and again: beside rounds of the inbox, and without them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn g_round() {
    for threads in [100usize, 2_000, 20_000] {
        let folder = tempfile::tempdir().unwrap();
        fill(folder.path(), threads);
        let store = Store::open(&folder.path().join("nova.db")).unwrap();
        println!("ROUND {threads} sessions");
        times("part: all rows, while the engine is held", || drop(store.rows(0).unwrap()));
        let finder = store.finder().unwrap();
        times("part: all rows of the list", || drop(finder.things().unwrap()));
        drop((finder, store));
        // The first look at all of them comes before.
        let host = starts(folder.path(), vec![], Limits { mail: Duration::from_secs(9_999), ..Limits::default() });
        let mut w = here(folder.path()).await;
        let t = Instant::now();
        loop {
            let a = uses();
            _ = tokio::time::timeout(Duration::from_secs(1), async { loop { _ = w.ear.next::<Down>().await } }).await;
            if since(a).cpu < 50.0 { break }
        }
        println!("  the first round of a new inbox: about {:.1} s", t.elapsed().as_secs_f64() - 1.0);
        drop(w); drop(host);
        tokio::time::sleep(Duration::from_secs(1)).await;
        for (what, mail) in [("without rounds", 9_999.0), ("a round, then a pause of 1 s", 1.0)] {
            let host = starts(folder.path(), vec![], Limits { mail: Duration::from_secs_f64(mail), ..Limits::default() });
            let mut w = here(folder.path()).await;
            tokio::time::sleep(Duration::from_secs(3)).await;
            let (a, began, mut all, mut id) = (uses(), Instant::now(), vec![], 0);
            while began.elapsed() < Duration::from_secs(10) {
                id += 1;
                let t = Instant::now();
                w.up(&Up::Get { id, get: Get::Paces });
                while !matches!(w.ear.next::<Down>().await.unwrap(), Down::Got { id: of, .. } if of == id) {}
                all.push(t.elapsed().as_secs_f64() * 1e3);
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            all.sort_by(f64::total_cmp);
            let over = |ms: f64| all.iter().filter(|it| **it > ms).count();
            let tops: Vec<_> = all.iter().rev().take(6).map(|it| it.round()).collect();
            println!("  {what}: {} asked, middle {:.2} ms, longest {tops:?}, over 16 ms: {}, over 50 ms: {}; {:?}", all.len(), all[all.len() / 2], over(16.0), over(50.0), since(a));
            drop(w); drop(host);
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

/// Many short logs, as helpers leave them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn h_files() {
    for files in [1_000usize, 10_000] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("made up");
        for f in 0..files {
            let place = home.join(format!("claude/projects/p{}/s{}/subagents", f % 40, f % 900));
            fs::create_dir_all(&place).unwrap();
            let mut to = std::io::BufWriter::new(fs::File::create(place.join(format!("s{f}.jsonl"))).unwrap());
            for n in 0..10 { claude(&mut to, f, n, now() - f as i64 * 600_000, "words") }
        }
        let quiet = || Limits { logs: Duration::from_secs(9_999), mail: Duration::from_secs(9_999), ..Limits::default() };
        let host = starts(folder.path(), agents(&home), quiet());
        let mut w = here(folder.path()).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        println!("FILES {files}");
        let (t, mut asks) = (Instant::now(), 1);
        while once(&mut w, 1).await.read < 100 { asks += 1; }
        println!("  first time: {asks} questions, {:.2} s", t.elapsed().as_secs_f64());
        let mut all = vec![];
        for n in 0..7 { let t = Instant::now(); once(&mut w, 2 + n).await; all.push(t.elapsed().as_secs_f64() * 1e3) }
        mid("nothing new", all);
        let a = uses();
        once(&mut w, 60).await;
        println!("    one more of them {:?}", since(a));
        fn walk(p: &Path) { for it in fs::read_dir(p).unwrap().flatten() { if it.file_type().unwrap().is_dir() { walk(&it.path()) } else { _ = it.metadata(); } } }
        times("part: walk", || walk(&home));
        drop(w); drop(host);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// So many things began a program or a thread on this computer until now, all together.
fn begun() -> u64 {
    fs::read_to_string("/proc/stat").unwrap().lines().find_map(|l| l.strip_prefix("processes ")).unwrap().trim().parse().unwrap()
}

/// The whole engine as people have it, with a window that is open and nobody at it. `NOVA_THREADS`, `NOVA_MB`, `NOVA_REST` in seconds.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn i_long_rest() {
    let of = |name: &str, or: usize| std::env::var(name).ok().and_then(|it| it.parse().ok()).unwrap_or(or);
    let (threads, mb, rest) = (of("NOVA_THREADS", 100), of("NOVA_MB", 20), of("NOVA_REST", 250));
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().join("made up");
    fill(folder.path(), threads);
    makes(&home, mb);
    let host = starts(folder.path(), agents(&home), Limits { calm: |_| true, ..Limits::default() });
    let mut w = here(folder.path()).await;
    let mut before = uses();
    loop {
        _ = tokio::time::timeout(Duration::from_secs(3), async { loop { _ = w.ear.next::<Down>().await } }).await;
        let is = since(before);
        before = uses();
        if is.cpu < 60.0 { break }
    }
    println!("LONG REST {threads} sessions, {mb} MB of logs, one window");
    // Each ten seconds of its own, so that what comes in rounds is seen.
    let (a, forks, mut each) = (uses(), begun(), vec![]);
    for _ in 0..rest / 10 {
        let a = uses();
        _ = tokio::time::timeout(Duration::from_secs(10), async { loop { _ = w.ear.next::<Down>().await } }).await;
        each.push(since(a).cpu.round());
    }
    let (it, minutes) = (since(a), rest as f64 / 60.0);
    println!("  each minute: {:.1} ms of CPU, {:.0} KB read, {:.0} KB written, {:.0} wakeups, at most {:.1} programs or threads begun",
        it.cpu / minutes, it.read as f64 / 1e3 / minutes, it.wrote as f64 / 1e3 / minutes, it.wakes as f64 / minutes, (begun() - forks) as f64 / minutes);
    println!("  CPU of each 10 s: {each:?}");
    drop(host);
}

/// The whole question from a window and back, by how many answers are known. The words of the logs are short.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn j_question() {
    for many in std::env::var("NOVA_ANSWERS").unwrap_or("20000,170000,500000".into()).split(',').map(|it| it.parse::<usize>().unwrap()) {
        let folder = tempfile::tempdir_in(std::env::var("NOVA_AT").unwrap_or_else(|_| std::env::temp_dir().display().to_string())).unwrap();
        let home = folder.path().join("made up");
        let files = many / 85;
        for f in 0..files {
            let at = now() - (f as i64 * 80 * 24 * 3_600_000 / files as i64) - 3_600_000;
            let place = home.join(if f % 4 == 3 { format!("codex/sessions/2026/12/{}", f % 28) } else { format!("claude/projects/p{}", f % 40) });
            fs::create_dir_all(&place).unwrap();
            let mut to = std::io::BufWriter::new(fs::File::create(place.join(format!("rollout-s{f}.jsonl"))).unwrap());
            if f % 4 == 3 { writeln!(to, r#"{{"timestamp":"{}","type":"session_meta","payload":{{"id":"c{f}","originator":"codex_cli_rs"}}}}"#, when(at)); writeln!(to, r#"{{"timestamp":"{}","type":"turn_context","payload":{{"model":"gpt-5"}}}}"#, when(at)); }
            for n in 1..=85 { if f % 4 == 3 { codex(&mut to, n, at + n as i64 * 9_000, "word") } else { claude(&mut to, f, n, at + n as i64 * 9_000, "word") } }
        }
        let quiet = Limits { logs: Duration::from_secs(9_999), mail: Duration::from_secs(9_999), ..Limits::default() };
        let host = starts(folder.path(), agents(&home), quiet);
        let mut w = here(folder.path()).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let ask = async |w: &mut Seat, id: u64| {
            w.up(&Up::Get { id, get: Get::Logged { since: now() - 90 * 24 * 3_600_000 } });
            loop { if let Down::Got { id: of, got } = w.ear.next::<Down>().await.unwrap() && of == id { return got } }
        };
        let t = Instant::now();
        loop { match ask(&mut w, 1).await { Ok(Got::Logged(it)) if it.read < 100 => {} Ok(_) => break, Err(no) => { println!("  {many}: no answer: {}", no.words); break } } }
        let first = t.elapsed().as_secs_f64();
        let (mut all, mut a, mut wrong) = (vec![], uses(), 0);
        for n in 0..9 {
            let mut to = OpenOptions::new().append(true).open(home.join("claude/projects/p0/rollout-s0.jsonl")).unwrap();
            claude(&mut to, 0, 1000 + n, now(), "word");
            drop(to);
            a = uses();
            let t = Instant::now();
            wrong += usize::from(ask(&mut w, 2 + n as u64).await.is_err());
            all.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let it = since(a);
        println!("  {many} answers, first read {first:.1} s, {wrong} of 9 without an answer, the last: {:.0} ms of CPU, {} KB written", it.cpu, it.wrote / 1000);
        mid("one line more", all);
        drop(w); drop(host);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
