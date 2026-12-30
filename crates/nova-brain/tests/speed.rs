//! How long everything takes with half a million messages:
//! `cargo test --release -p nova-brain --test speed -- --ignored --nocapture`.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

use nova_brain::{Brain, Came};
use nova_model::brain::{DoTalk, Kind, Look, MailWay, Pile, Which};
use std::time::Instant;

const DAY: i64 = 24 * 3_600_000;
const NOW: i64 = 1_800_000_000_000;

/// In milliseconds. The fastest of so many is what the work itself takes; the rest is what else this computer does.
fn times(name: &str, most: f64, mut does: impl FnMut()) -> bool {
    let mut all: Vec<f64> = (0..15)
        .map(|_| {
            let began = Instant::now();
            does();
            began.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    all.sort_by(f64::total_cmp);
    println!("{name:<34} {:>8.2} ms  middle {:>8.2} ms  may take {most} ms", all[0], all[7]);
    all[0] <= most
}

#[test]
#[ignore = "a measurement"]
fn half_a_million_messages() {
    let many: usize = std::env::var("NOVA_MANY").ok().and_then(|it| it.parse().ok()).unwrap_or(500_000);
    let folder = tempfile::tempdir().unwrap();
    // Whoever measures the host next wants the same file.
    let kept = std::env::var("NOVA_KEEP").map(Into::into);
    let mut it = Brain::open(&kept.unwrap_or(folder.path().to_path_buf()).join("brain.db")).unwrap();
    for (key, kind) in
        [("mail", Kind::Mail), ("chat", Kind::Message), ("github", Kind::Service), ("agents", Kind::Agent)]
    {
        it.feed(key, kind, key, "").unwrap();
        it.lets_agents(key, true).unwrap();
    }
    let words = ["orchard", "paper", "invoice", "market", "stand", "crate", "press", "plum", "till", "thursday"];
    let began = Instant::now();
    for pack in (0..many).collect::<Vec<_>>().chunks(5_000) {
        let all: Vec<_> = pack
            .iter()
            .map(|n| {
                let says = (0..24).map(|k| words[(n * 7 + k * k * 3 + n / 11) % 10]).collect::<Vec<_>>().join(" ");
                Came {
                    ext: n.to_string(),
                    talk: (n / 5).to_string(),
                    title: format!("About {} {}", words[n / 5 % 10], n / 5),
                    handle: format!("p{}@example.com", n / 5 % 4_000),
                    name: format!("Person {}", n / 5 % 4_000),
                    // Five years of it, the newest last.
                    at: NOW - (many - n) as i64 * (5 * 365 * DAY / many as i64),
                    text: format!("{says} number{n}{}", if n % 9 == 0 { "?" } else { "" }),
                    bulk: n / 5 % 3 == 0,
                    ..Came::default()
                }
            })
            .collect();
        // Every fourth talk is of the same source.
        for (k, feed) in ["mail", "chat", "github", "agents"].iter().enumerate() {
            let own: Vec<_> = all.iter().filter(|it| it.ext.parse::<usize>().unwrap() / 5 % 4 == k).cloned().collect();
            it.put(feed, &own, None, NOW).unwrap();
        }
    }
    let took = began.elapsed().as_secs_f64();
    let size = std::fs::metadata(it.file()).unwrap().len() / 1_000_000;
    println!("{many} messages in {took:.1} s, {:.0} a second, {size} MB", many as f64 / took);
    let look = |words: &str, pile, which| Look { words: words.into(), pile, which, count: 60, ..Look::default() };
    let id = it.stream(&look("", None, Which::Open), NOW).unwrap().talks[0].id;
    let sql = |it: &Brain, sql: &str, words: &str| _ = it.ask(sql, words, None).unwrap();
    let fine = [
        times("open the inbox", 16.0, || _ = it.stream(&look("", None, Which::Open), NOW).unwrap()),
        times("a copy for another computer", 32.0, || {
            let all = it.stream(&Look { count: 500, ..Look::default() }, NOW).unwrap().talks;
            _ = it.said(&all.iter().map(|it| it.id).collect::<Vec<_>>(), 8, 1 << 20).unwrap();
        }),
        times("one pile", 16.0, || _ = it.stream(&look("", Some(Pile::People), Which::Open), NOW).unwrap()),
        times("the archive", 16.0, || _ = it.stream(&look("", None, Which::Done), NOW).unwrap()),
        times("find a rare word", 16.0, || _ = it.stream(&look("number4711", None, Which::Open), NOW).unwrap()),
        times("find a common word", 50.0, || _ = it.stream(&look("plum", None, Which::Open), NOW).unwrap()),
        times("open one talk", 8.0, || _ = it.talk(id).unwrap()),
        times("agent: words", 50.0, || sql(&it, "", "number4711")),
        times("agent: common words", 100.0, || sql(&it, "", "plum thursday")),
        times("agent: who waits", 100.0, || {
            sql(
                &it,
                "SELECT id, title, who FROM talks WHERE waits = 1 AND state IN ('new', 'seen') ORDER BY at LIMIT 20",
                "",
            );
        }),
        times("agent: all of one person", 100.0, || {
            sql(
                &it,
                "SELECT e.at, e.text FROM people p JOIN entries e ON e.person = p.id WHERE p.name = 'Person 7' ORDER BY e.at DESC LIMIT 20",
                "",
            );
        }),
        times("agent: a part of a name", 100.0, || {
            sql(
                &it,
                "SELECT talk, text FROM entries WHERE person IN (SELECT id FROM people WHERE name LIKE '%son 77%') ORDER BY at DESC LIMIT 20",
                "",
            );
        }),
    ];
    let done = times("mark one as done", 16.0, || _ = it.does(&[id], &DoTalk::Done, "you", NOW).unwrap());
    assert!(done && fine.iter().all(|it| *it), "something takes too long");
}

/// A mailbox of 200,000 letters from before there were Received and Sent, in 80,000 conversations.
/// `cargo test --release -p nova-brain --test speed two_hundred -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn two_hundred_thousand_letters_from_before() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("brain.db");
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch(include_str!("../src/schema.sql")).unwrap();
    db.execute_batch(&format!(
        "BEGIN;
         INSERT INTO feeds(key,kind,name) VALUES('mail','mail','Mail');
         WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<80000)
         INSERT INTO talks(id, feed, ext, title, at, many, stand, line) SELECT i,'mail',i,'Proof '||i,{NOW}-i*60000,2,i%2+(i%10=0)*2,'Ready?' FROM n;
         WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<200000)
         INSERT INTO entries(id,talk,feed,ext,mine,at,text) SELECT i, 1+i%80000,'mail',i,i%3=0,{NOW}-(1+i%80000)*60000-(200000-i)/80000,
            'Is the proof ready? '||replace(hex(zeroblob(750)),'0','a ')||i FROM n;
         COMMIT;"
    ))
    .unwrap();
    drop(db);
    println!("{} MB", std::fs::metadata(&file).unwrap().len() / 1_000_000);
    let began = Instant::now();
    let it = Brain::open(&file).unwrap();
    println!("open: {:?}", began.elapsed());
    let mut it = it;
    let began = Instant::now();
    let page = it.stream(&Look { count: 60, days: vec![NOW - DAY], ..Look::default() }, NOW).unwrap();
    println!("the first list: {:?}, {} lines", began.elapsed(), page.talks.len());
    // As the engine does it, without its pauses of 20 ms.
    let (began, mut longest, mut pieces) = (Instant::now(), std::time::Duration::ZERO, 0);
    loop {
        let one = Instant::now();
        let more = it.sorts_old(200).unwrap();
        longest = longest.max(one.elapsed());
        pieces += 1;
        if !more {
            break;
        }
    }
    println!("sorted: {:?} in {pieces} pieces, the longest {longest:?}", began.elapsed());
    for way in [MailWay::Received, MailWay::Sent, MailWay::NoAnswer] {
        let began = Instant::now();
        let look = Look { way: Some(way), ways: true, count: 60, ..Look::default() };
        let page = it.stream(&look, NOW).unwrap();
        println!("{way:?}: {:?}, {} lines, open {}", began.elapsed(), page.talks.len(), page.open);
    }
    drop(it);
    let began = Instant::now();
    drop(Brain::open(&file).unwrap());
    println!("open once more: {:?}", began.elapsed());
}
