//! What one step of an agent costs in a long talk: `cargo run --release -p nova-desk --example long`. Turns of ten, the last
//! one goes on. The time is the usual one of 200, because a busy computer makes some steps ten times as long. Behind it stand
//! the thousands of instructions, which are the same on a busy one: only a Mac says them.
#![allow(clippy::unwrap_used)]

use std::{hint::black_box, time::Instant};

use nova_desk::{Desk, View};
use nova_model::*;
use uuid::Uuid;

const ROAD: &str = "here";
const T: Ms = 1_790_000_000_000;
const STEPS: u64 = 200;

fn id(n: u128) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n.wrapping_mul(0x9e37_79b9_7f4a_7c15) & ((1 << 62) - 1))
}

/// Instructions that this program did so far.
#[cfg(target_os = "macos")]
fn done() -> u64 {
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, kind: i32, to: *mut u64) -> i32;
    }
    let mut all = [0_u64; 64];
    // SAFETY: this program itself, and more room than kind 4 fills: a name of 16 bytes and 35 numbers.
    unsafe { proc_pid_rusage(std::process::id() as i32, 4, all.as_mut_ptr()) };
    all[2 + 29]
}

#[cfg(not(target_os = "macos"))]
fn done() -> u64 {
    0
}

fn talk() -> ThingId {
    ThingId(id(1_000_000))
}

fn item(n: u64, rev: Rev, last: u64) -> Item {
    let words = "The upload stops because the page reloads while the file is on its way. ";
    let body = match n % 10 {
        // The last turn has no end.
        1 if n < last => {
            let text = words.repeat(2);
            Body::Said(Said {
                by: Who::Me,
                text,
                files: vec![],
                pick: None,
                sent: Sent::Taken,
                answers: vec![],
                left_out: false,
                chosen: vec![],
            })
        }
        9 if n < last => Body::Words { text: words.repeat(6), done: true },
        0 if n < last => Body::Ended(Ended { why: Why::Done, took: 60_000, ..Ended::default() }),
        _ => Body::Call(Call {
            tool: Tool::Read,
            target: format!("src/pages/upload/part-{}.tsx", n % 97),
            result: format!("{rev} lines"),
            state: CallState::Done,
            took: Some(120),
            ..Call::default()
        }),
    };
    let run = Some(RunId(id(4_000_000 + (n / 10) as u128)));
    Item { id: ItemId(id(3_000_000 + n as u128)), thing: talk(), n, rev, at: T, run, stands: None, body }
}

fn main() {
    println!("entries        one more step     the same again    keys of its rows");
    for many in [200_u64, 1_000, 3_000, 10_000, 30_000] {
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
        desk.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) });
        let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
        let space = WorkspaceId(id(2_000_000));
        let mut thing = Thing::new(talk(), space, kind, "Make the upload page work on phone".into(), T);
        (thing.rev, thing.mark) = (1, Mark::Working { work: Work::Read });
        desk.hear(ROAD, Down::Rows { rev: 1, rows: vec![Row::Thing(thing)], anew: true });
        desk.go(View::Thing(talk()));
        desk.take();
        let last = many + STEPS + 1;
        let items = (1..=many).map(|n| item(n, n, last)).collect();
        desk.hear(ROAD, Down::Items { thing: talk(), rev: many, items, older: Some(false), anew: true });
        desk.take();
        assert!(desk.rows(talk()) > 10);
        let mut all = [vec![], vec![], vec![]];
        for step in 1..=STEPS {
            for (which, n) in [(0, many + step), (1, many + step)] {
                let rev = many + 2 * step + which as u64;
                let items = vec![item(n, rev, last)];
                let (began, before) = (Instant::now(), done());
                desk.hear(ROAD, Down::Items { thing: talk(), rev, items, older: None, anew: false });
                black_box(desk.take());
                all[which].push((began.elapsed().as_secs_f64() * 1e6, done() - before));
            }
            let (began, before) = (Instant::now(), done());
            black_box(desk.row_ids(talk()).fold(0_u64, |sum, (_, version)| sum.wrapping_add(version.into())));
            all[2].push((began.elapsed().as_secs_f64() * 1e6, done() - before));
        }
        let usual = all.map(|it| {
            let (mut times, mut work): (Vec<_>, Vec<_>) = it.into_iter().unzip();
            times.sort_by(f64::total_cmp);
            work.sort_unstable();
            format!("{:.0} µs, {} k", times[times.len() / 2], work[work.len() / 2] / 1_000)
        });
        println!("{many:7}   {:>18} {:>18} {:>18}", usual[0], usual[1], usual[2]);
    }
}
