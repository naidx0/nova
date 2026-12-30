//! What the open talk costs: `cargo run --release -p nova-desk --example open_talk -- [paging|grow|type|switch|rows|step|text]`.
#![allow(clippy::unwrap_used)]

use nova_desk::{Desk, Out, Part, View, words};
use nova_model::*;
use std::{hint::black_box, time::Instant};
use uuid::Uuid;

const ROAD: &str = "here";
const T: Ms = 1_790_000_000_000;
const WORDS: &str = "The upload stops because the page reloads while the file is on its way. ";

fn id(n: u128) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n.wrapping_mul(0x9e37_79b9_7f4a_7c15) & ((1 << 62) - 1))
}
fn talk(at: u64) -> ThingId {
    ThingId(id(1_000_000 + at as u128))
}
fn nova() -> ThingId {
    ThingId(id(3))
}

/// Turns of ten. `open`: the last one has no end.
fn item(of: ThingId, n: u64, last: u64) -> Item {
    let body = match n % 10 {
        1 => Body::Said(Said {
            by: Who::Me,
            text: WORDS.repeat(2),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
        }),
        9 => Body::Words { text: WORDS.repeat(6), done: true },
        0 if n < last => Body::Ended(Ended { why: Why::Done, took: 60_000, ..Ended::default() }),
        _ => Body::Call(Call {
            tool: if n % 3 == 0 { Tool::Run } else { Tool::Read },
            target: format!("src/pages/upload/part-{}.tsx", n % 97),
            result: "220 lines".into(),
            state: CallState::Done,
            took: Some(120),
            ..Call::default()
        }),
    };
    let run = Some(RunId(id(4_000_000 + (n / 10) as u128)));
    let own = n as u128 + (of.0.as_u128() & 0xffff) * 10_000_000;
    Item { id: ItemId(id(30_000_000 + own)), thing: of, n, rev: n, at: T, run, stands: None, body }
}

fn us(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e6
}

fn mid(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!("{:9.1} ({:.1}..{:.1})", all[all.len() / 2], all[0], all[all.len() - 1])
}

fn desk(talks: u64) -> Desk {
    let mut desk = Desk::open([], T, [7; 16]);
    let host = Host {
        id: HostId(id(1)),
        name: "PC".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    desk.link(ROAD);
    desk.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: nova() });
    let thing = |of: ThingId, name: &str| {
        let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
        let mut it = Thing::new(of, WorkspaceId(id(2_000_000)), kind, name.into(), T);
        (it.rev, it.mark) = (1, Mark::Working { work: Work::Read });
        Row::Thing(it)
    };
    let mut rows: Vec<_> = (0..talks).map(|n| thing(talk(n), &format!("Make the upload work {n}"))).collect();
    rows.push(thing(nova(), "Nova"));
    desk.hear(ROAD, Down::Rows { rev: 1, rows, anew: true });
    desk.take();
    desk
}

fn fill(desk: &mut Desk, of: ThingId, from: u64, last: u64) -> f64 {
    desk.go(View::Thing(of));
    desk.take();
    let items = (from..=last).map(|n| item(of, n, last)).collect();
    let began = Instant::now();
    desk.hear(ROAD, Down::Items { thing: of, rev: last, items, older: Some(from > 1), anew: true });
    desk.take();
    us(began)
}

fn news(desk: &mut Desk, of: ThingId, it: Item) -> f64 {
    let began = Instant::now();
    desk.hear(ROAD, Down::Items { thing: of, rev: it.rev, items: vec![it], older: None, anew: false });
    black_box(desk.take());
    us(began)
}

const SIZES: [u64; 4] = [100, 1_000, 10_000, 100_000];

fn main() {
    let which = std::env::args().nth(1).unwrap_or_default();
    let on = |it: &str| which.is_empty() || which == it;
    const LAST: u64 = 200_000;
    if on("paging") {
        println!("one older page of 100 when so many are loaded, µs; opening them all at once, µs");
        for many in SIZES {
            for of in [talk(0), nova()] {
                let mut d = desk(1);
                let all = fill(&mut d, of, LAST - many + 1, LAST);
                let mut pages = vec![];
                for at in 0..7_u64 {
                    let first = LAST - many + 1 - at * 100;
                    d.scrolled_up(of);
                    let id = d
                        .take()
                        .into_iter()
                        .find_map(|it| match it {
                            Out::Say { up: Up::Get { id, get: Get::Older { .. } }, .. } => Some(id),
                            _ => None,
                        })
                        .unwrap();
                    let items = (first - 100..first).rev().map(|n| item(of, n, LAST)).collect();
                    let began = Instant::now();
                    d.hear(ROAD, Down::Got { id, got: Ok(Got::Older { items, older: true }) });
                    black_box(d.take());
                    pages.push(us(began));
                }
                let who = if of == nova() { "nova" } else { "talk" };
                println!("{who} {many:7} page {}   all {all:.0}", mid(pages));
            }
        }
    }
    if on("step") {
        println!("one more step / the same step changed / end of a turn, µs");
        for many in SIZES {
            for of in [talk(0), nova()] {
                let mut d = desk(1);
                fill(&mut d, of, 1, many);
                let last = many + 400;
                let (mut new, mut same, mut ends) = (vec![], vec![], vec![]);
                for n in many + 1..many + 300 {
                    let time = news(&mut d, of, item(of, n, last));
                    if n % 10 == 0 { ends.push(time) } else { new.push(time) }
                    let mut it = item(of, n, last);
                    it.rev += 1;
                    if let Body::Call(call) = &mut it.body {
                        call.result = "221 lines".into();
                        same.push(news(&mut d, of, it));
                    }
                }
                let who = if of == nova() { "nova" } else { "talk" };
                println!("{who} {many:7} new {} same {} end {}", mid(new), mid(same), mid(ends));
            }
        }
    }
    if on("grow") {
        println!("one fragment of 6 letters, in and out, and its row read, µs, by loaded items and length so far");
        for many in [100, 100_000] {
            for thought in [false, true] {
                for long in [0_usize, 10_000, 100_000, 1_000_000, 4_000_000] {
                    let of = talk(0);
                    let mut d = desk(1);
                    fill(&mut d, of, 1, many + 1);
                    let text = WORDS.repeat(long / WORDS.len() + 1)[..long].to_owned();
                    let body = if thought {
                        Body::Thought { text, took: None }
                    } else {
                        Body::Words { text, done: false }
                    };
                    let it = Item { body, ..item(of, many + 2, many + 2) };
                    let id = it.id;
                    let whole = news(&mut d, of, it);
                    let (mut all, mut row) = (vec![], vec![]);
                    for at in 0..300_u64 {
                        let down = Down::Grow { thing: of, item: id, at: long as u64 + at * 6, text: " words".into() };
                        let began = Instant::now();
                        d.hear(ROAD, down);
                        black_box(d.take());
                        all.push(us(began));
                        let began = Instant::now();
                        black_box(d.row(of, d.rows(of) - 1));
                        black_box(d.thinks(of).map(|it| d.by_name(of, it.text).len()));
                        row.push(us(began));
                    }
                    println!("items {many:7} thought {thought:5} length {long:8} fragment {} row {} came whole {whole:.0}", mid(all), mid(row));
                }
            }
        }
    }
    if on("rows") {
        println!("reading 30 rows as a picture does (row, told, step), µs, at the end and at the beginning");
        for many in SIZES {
            for of in [talk(0), nova()] {
                let mut d = desk(1);
                fill(&mut d, of, 1, many);
                let rows = d.rows(of);
                let mut read = |from: usize| {
                    let all = (0..15).map(|_| {
                        let began = Instant::now();
                        for at in from..(from + 30).min(rows) {
                            black_box(d.row(of, at));
                            black_box(d.told(of, at));
                            black_box(d.step(of, at));
                            black_box(d.unnamed(of, at));
                        }
                        us(began)
                    });
                    mid(all.collect())
                };
                let (end, begin) = (read(rows.saturating_sub(30)), read(0));
                let mine = (0..rows).find(|at| matches!(d.row(of, *at), Some(it) if matches!(it.is, nova_desk::Is::Said(_)))).unwrap();
                let one: Vec<_> = (0..15).map(|_| { let began = Instant::now(); black_box(d.row(of, mine)); us(began) }).collect();
                let began = Instant::now();
                let keys = d.row_ids(of).fold(0_u64, |a, it| a.wrapping_add(it.1.into()));
                black_box(keys);
                let keys = us(began);
                let id = d.row(of, 1).unwrap().id;
                let fold = (0..rows).find_map(|at| d.row(of, at).filter(|it| it.id.part == Part::Fold).map(|it| it.id)).unwrap_or(id);
                let opens: Vec<_> = (0..8).map(|_| { let began = Instant::now(); d.unfold(of, fold); black_box(d.take()); us(began) }).collect();
                let who = if of == nova() { "nova" } else { "talk" };
                println!("{who} {many:7} ({rows} rows) end {end} begin {begin} first message {} all keys {keys:.0} unfold the first {}", mid(one), mid(opens));
                if many <= 10_000 {
                    let began = Instant::now();
                    black_box(d.talk(of).count());
                    println!("     every row once {:.0}", us(began));
                }
            }
        }
    }
    if on("steer") {
        println!("a message said into the work: it comes, one more step, it is read, one more step, µs");
        for many in SIZES {
            let of = talk(0);
            let mut d = desk(1);
            // What was there is ten less than a whole turn, and goes on.
            fill(&mut d, of, 1, many + 5);
            let mut all = [vec![], vec![], vec![], vec![]];
            let far = many + 1_000;
            let mut n = many + 6;
            let run = item(of, n, far).run;
            let step = |n: u64| Item { run, ..item(of, if n % 10 < 2 || n % 10 == 9 { n * 10 + 3 } else { n }, far) };
            for _ in 0..5 {
                let mut said = |sent: Sent, stands: Option<u64>, run: Option<RunId>, rev: u64, n: u64| {
                    let text = "And look at the other page as well".into();
                    let body = Body::Said(Said { by: Who::Me, text, files: vec![], pick: None, sent, answers: vec![], left_out: false });
                    Item { body, stands, run, rev, n, ..item(of, n, far) }
                };
                let it = said(Sent::Waiting, None, None, n, n);
                all[0].push(news(&mut d, of, it));
                all[1].push(news(&mut d, of, Item { n: n + 1, ..step(n + 1) }));
                let it = said(Sent::Taken, Some(n + 1), run, n + 1, n);
                all[2].push(news(&mut d, of, it));
                all[3].push(news(&mut d, of, Item { n: n + 2, ..step(n + 2) }));
                n += 3;
            }
            println!("{many:7} {}", all.map(mid).join(" | "));
        }
    }
    if on("jump") {
        // `more`: how many the engine gives from the second question on. The desk asks for 100 each time as it is today;
        // more than it asked for shows what a bigger question would bring, without a change in the desk.
        println!("a jump to a message so far back (100 are open): questions, items, ms with this way there and back, ms of the desk's own");
        for back in [500_u64, 1_000, 5_000, 20_000] {
            for more in [100_u64, 500] {
                for way in [0_u64, 60, 300] {
                    // The long ones are counted, not waited for.
                    let waits = back <= 5_000;
                    let mut own = vec![];
                    let (mut asked, mut came, mut whole) = (0, 0, vec![]);
                    for _ in 0..if way == 0 { 5 } else { 1 } {
                        let mut d = desk(1);
                        let of = talk(0);
                        d.go(View::Thing(of));
                        let fence = d.take().into_iter().find_map(|it| match it {
                            Out::Say { up: Up::Get { id, get: Get::Older { count: 0, .. } }, .. } => Some(id),
                            _ => None,
                        });
                        let items = (LAST - 99..=LAST).map(|n| item(of, n, LAST)).collect();
                        d.hear(ROAD, Down::Items { thing: of, rev: LAST, items, older: Some(true), anew: true });
                        d.hear(ROAD, Down::Got { id: fence.unwrap(), got: Ok(Got::Older { items: vec![], older: false }) });
                        d.take();
                        let far = item(of, LAST - back, LAST).id;
                        (asked, came) = (0, 0);
                        let began = Instant::now();
                        let mut busy = 0.0;
                        let mut first = LAST - 99;
                        let mut at = Instant::now();
                        d.go_to(of, Some(far));
                        loop {
                            let outs = d.take();
                            busy += us(at);
                            if outs.iter().any(|it| matches!(it, Out::Show(nova_desk::Show::At { .. }))) {
                                break;
                            }
                            let id = outs.into_iter().find_map(|it| match it {
                                Out::Say { up: Up::Get { id, get: Get::Older { .. } }, .. } => Some(id),
                                _ => None,
                            });
                            let id = id.expect("it asks on until it is there");
                            let count = if asked == 0 { 100 } else { more };
                            (asked, came) = (asked + 1, came + count);
                            let items = (first - count..first).rev().map(|n| item(of, n, LAST)).collect();
                            first -= count;
                            if waits {
                                std::thread::sleep(std::time::Duration::from_millis(way));
                            }
                            at = Instant::now();
                            d.hear(ROAD, Down::Got { id, got: Ok(Got::Older { items, older: true }) });
                        }
                        own.push(busy / 1e3);
                        whole.push(us(began) / 1e3);
                    }
                    let waited = if waits { format!("{:.0}", whole[0]) } else { "not waited".into() };
                    println!("back {back:6} pages of {more} way {way:3}: {asked:3} questions {came:6} items {waited:>10} ms | {}", mid(own));
                }
            }
        }
    }
    if on("why") {
        println!("at the beginning of a talk of 100,000, µs for each call on 30 rows");
        for of in [talk(0), nova()] {
            let mut d = desk(1);
            fill(&mut d, of, 1, 100_000);
            let one = |it: &dyn Fn(usize)| { let began = Instant::now(); (0..30).for_each(it); us(began) };
            println!("row {:.0} told {:.0} step {:.0} unnamed {:.0}", one(&|at| _ = black_box(d.row(of, at))), one(&|at| _ = black_box(d.told(of, at))),
                one(&|at| _ = black_box(d.step(of, at))), one(&|at| _ = black_box(d.unnamed(of, at))));
            for at in 0..12 {
                let began = Instant::now();
                let kind = d.row(of, at).map(|it| format!("{:?}", it.is).chars().take(12).collect::<String>());
                println!("   {at} {:?} {:.0}", kind, us(began));
            }
        }
    }
    if on("type") {
        println!("one letter, typed and out, µs, and how much goes to the disk, by letters in the box and files");
        for files in [0_usize, 100] {
            for long in [10_usize, 1_000, 10_000, 100_000, 1_000_000] {
                let of = talk(0);
                let mut d = desk(1);
                fill(&mut d, of, 1, 100);
                d.attach(of, (0..files).map(|n| format!("/Users/me/pictures/of/the/page/{n}.png")).collect());
                let mut text = WORDS.repeat(long / WORDS.len() + 1)[..long].to_owned();
                d.typed(of, &text);
                d.take();
                let (mut times, mut bytes) = (vec![], 0);
                for at in 0..60 {
                    text.push(if at % 6 == 5 { ' ' } else { 'a' });
                    d.time(T + at * 100);
                    let began = Instant::now();
                    d.typed_by_hand(of, &text);
                    let outs = d.take();
                    times.push(us(began));
                    for out in outs {
                        match out {
                            Out::Keep { bytes: Some(it), .. } => bytes += it.len(),
                            Out::Say { up: Up::Do(it), .. } => {
                                if let Act::Draft(_) = it.act {
                                    d.hear(ROAD, Down::Done { id: it.id, outcome: Outcome::Ok });
                                }
                            }
                            _ => {}
                        }
                    }
                }
                println!("files {files:3} letters {long:8} {} bytes kept for a letter {}", mid(times), bytes / 60);
            }
        }
    }
    if on("switch") {
        println!("going from one long talk to another and back, both here, µs");
        for many in SIZES {
            let mut d = desk(2);
            fill(&mut d, talk(0), 1, many);
            fill(&mut d, talk(1), 1, many);
            let all = (0..20).map(|n| {
                let began = Instant::now();
                d.go(View::Thing(talk(n % 2)));
                black_box(d.take());
                us(began)
            });
            let all = mid(all.collect());
            let idle: Vec<_> = (0..50).map(|_| { let began = Instant::now(); black_box(d.take()); us(began) }).collect();
            println!("{many:7} {all} nothing to do {}", mid(idle));
        }
    }
    if on("text") {
        println!("words::* on a whole answer, µs");
        for size in [10_000_usize, 100_000, 1_000_000] {
            let fill = |it: &str| it.repeat(size / it.len() + 1);
            let plain = fill(&format!("{}\n\n", WORDS.repeat(4)));
            let list = fill(&format!("- {WORDS}\n"));
            let table = format!("| File | Lines | What |\n|---|---|---|\n{}", fill("| src/upload.rs | 220 | Reads the file again when it is gone |\n"));
            let windows = fill(&format!("{WORDS}[upload.rs](C:\\work\\nova\\src\\upload.rs) {WORDS}\n\n"));
            let mac = fill(&format!("{WORDS}[upload.rs](/Users/me/nova/src/upload.rs) {WORDS}\n\n"));
            let code = format!("```rust\n{}", fill("    let it = self.one(); // reads the file again\n"));
            for (name, text) in [("plain", plain), ("list", list), ("table", table), ("links C:", windows), ("links /", mac), ("code", code)] {
                let time = |it: &dyn Fn() -> usize| mid((0..5).map(|_| { let began = Instant::now(); black_box(it()); us(began) }).collect());
                println!(
                    "{size:8} {name:9} drives {} on its way {} numbers {} columns {}",
                    time(&|| words::drives(&text).len()),
                    time(&|| { let (at, it) = words::on_its_way_with(&text, true); at + it.len() }),
                    time(&|| words::numbers(&text).len()),
                    time(&|| words::columns(&text).len()),
                );
                println!("                    thought begins {} before the end", text.len() - words::on_its_way_with(&text, true).0);
            }
        }
    }
}
