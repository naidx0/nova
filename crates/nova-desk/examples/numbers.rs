//! How long the desk takes and how much it holds, at its largest: `cargo run --release -p nova-desk --example numbers`.
//! One run in one process; run it several times for the spread. Bytes are what was asked of the allocator and not given
//! back, so they are the same everywhere.
#![allow(clippy::unwrap_used)]

use nova_desk::{Desk, Out, View};
use nova_model::*;
use peak_alloc::PeakAlloc;
use std::{hint::black_box, time::Instant};
use uuid::Uuid;

#[global_allocator]
static HELD: PeakAlloc = PeakAlloc;

const ROAD: &str = "here";
const T: Ms = 1_790_000_000_000;
const THREADS: usize = 5_000;
const SPACES: usize = 100;
const ITEMS: u64 = 100_000;
const PIECES: usize = 20_000;

fn id(n: u128) -> Uuid {
    // As the real ones: the time first, then chance.
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n.wrapping_mul(0x9e37_79b9_7f4a_7c15) & ((1 << 62) - 1))
}

fn long() -> ThingId {
    ThingId(id(1_000_000))
}

fn rows() -> Vec<Row> {
    let space = |at: usize| WorkspaceId(id(2_000_000 + at as u128));
    let spaces = (0..SPACES).map(|at| {
        let (name, folder) = (format!("Workspace {at}"), Some(format!("C:/work/workspace-{at}")));
        Row::Workspace(Workspace {
            id: space(at),
            rev: at as u64 + 1,
            name,
            folder,
            closed: false,
            made: T,
            skills_off: vec![],
            own_accounts: Default::default(),
        })
    });
    let pick = Pick { agent: "claude".into(), model: Some("opus".into()), effort: Some("high".into()) };
    let things = (0..THREADS).map(|at| {
        Row::Thing(Thing {
            rev: (SPACES + at) as u64 + 1,
            line: "Changed the upload page and ran its tests".into(),
            mark: if at < 13 { Mark::Working { work: Work::Think } } else { Mark::Seen },
            settled: at % 5 == 4,
            ..Thing::new(
                ThingId(id(1_000_000 + at as u128)),
                space(at % SPACES),
                Kind::Thread { pick: Some(pick.clone()) },
                format!("Make the upload page work on phone number {at}"),
                T - at as i64 * 60_000,
            )
        })
    });
    spaces.chain(things).collect()
}

/// Turns of ten: a message, a thought, six calls, an answer, the end. The last answer is still being written.
fn item(n: u64) -> Item {
    let call = |tool: Tool, changes: Option<Changes>| {
        Body::Call(Call {
            out: String::new(),
            tool,
            target: format!("src/pages/upload/part-{}.tsx", n % 97),
            result: "220 lines".into(),
            state: CallState::Done,
            took: Some(120),
            changes,
            ..Call::default()
        })
    };
    let words = "The upload stops because the page reloads while the file is on its way. ";
    let body = match n % 10 {
        _ if n == ITEMS => Body::Words { text: String::new(), done: false },
        1 => {
            let (text, pick) = (words.repeat(2), None);
            Body::Said(Said {
                by: Who::Me,
                text,
                files: vec![],
                pick,
                sent: Sent::Taken,
                answers: vec![],
                left_out: false,
                chosen: vec![],
            })
        }
        2 => Body::Thought { text: words.into(), took: Some(2_000) },
        3 | 4 => call(Tool::Read, None),
        5..=7 => call(Tool::Write, Some(Changes { files: 1, added: 9, removed: 3 })),
        8 => call(Tool::Run, None),
        9 => Body::Words { text: words.repeat(6), done: true },
        _ => Body::Ended(Ended { why: Why::Done, took: 60_000, ..Ended::default() }),
    };
    let run = Some(RunId(id(4_000_000 + (n / 10) as u128)));
    Item { id: ItemId(id(3_000_000 + n as u128)), thing: long(), n, rev: n, at: T, run, stands: None, body }
}

/// Everything there is to do, as an app would: answers questions, and gives back what is to be kept.
fn act(desk: &mut Desk) -> (Vec<(String, Vec<u8>)>, Vec<Up>) {
    let (mut kept, mut said) = (vec![], vec![]);
    for out in desk.take() {
        match out {
            Out::Keep { name, bytes: Some(bytes), .. } => kept.push((name, bytes)),
            Out::Say { up, .. } => said.push(up),
            _ => {}
        }
    }
    (kept, said)
}

fn welcome() -> Down {
    let host = Host {
        id: HostId(id(1)),
        name: "PC".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) }
}

fn us(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e6
}

fn mb(from: usize) -> f64 {
    HELD.current_usage().saturating_sub(from) as f64 / 1_048_576.0
}

/// The usual one, the slowest of a hundred, and the slowest.
fn spread(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!(
        "{:.1} µs, one in 100 over {:.1}, slowest {:.1}",
        all[all.len() / 2],
        all[all.len() * 99 / 100],
        all[all.len() - 1]
    )
}

fn main() {
    // Last time: the whole list came, 30 tabs and 20 drafts stayed.
    let mut last = Desk::open([], T, [7; 16]);
    last.link(ROAD);
    last.hear(ROAD, welcome());
    last.hear(ROAD, Down::Rows { rev: 9_999, rows: rows(), anew: true });
    let (mut kept, said) = act(&mut last);
    for up in said {
        if let Up::Get { id, get: Get::Older { .. } } = up {
            last.hear(ROAD, Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) });
        }
    }
    for at in 0..30 {
        let thing = last.threads()[at];
        last.go(View::Thing(thing));
        if at < 20 {
            last.typed(thing, "half a thought about this");
        }
        kept.extend(act(&mut last).0);
    }
    last.go(View::Thing(long()));
    last.leave();
    kept.extend(act(&mut last).0);
    drop(last);
    // The disk holds the last one of each.
    let pieces: std::collections::BTreeMap<_, _> = kept.into_iter().collect();
    let size: usize = pieces.values().map(Vec::len).sum();
    let pieces: Vec<_> = pieces.into_iter().collect();

    let read = pieces.clone();
    let from = HELD.current_usage() - size;
    let start = Instant::now();
    let mut desk = Desk::open(read, T + 1, [9; 16]);
    act(&mut desk);
    // As many lines as a window shows.
    let names = desk.threads().iter().take(40).filter_map(|t| desk.entry(*t)).map(|e| e.name.len()).sum::<usize>();
    println!("start with {THREADS} threads, {} pieces of {} KB: {:.2} ms", pieces.len(), size / 1024, us(start) / 1e3);
    assert!(names > 0 && desk.projects().len() == SPACES);
    println!("memory for them: {:.1} MB", mb(from));

    desk.link(ROAD);
    desk.hear(ROAD, welcome());
    act(&mut desk);
    let from = HELD.current_usage();
    let page = |from: u64, to: u64| (from..=to).map(item).collect::<Vec<_>>();
    let items = page(ITEMS - 99, ITEMS);
    let start = Instant::now();
    desk.hear(ROAD, Down::Items { thing: long(), rev: ITEMS, items, older: Some(true), anew: true });
    act(&mut desk);
    let screen: usize =
        (desk.rows(long()).saturating_sub(40)..desk.rows(long())).filter_map(|at| desk.row(long(), at)).count();
    println!("open the thread at its end, with a screen of rows: {:.0} µs ({screen} rows)", us(start));

    let mut pages = vec![];
    while desk.around(long()).older {
        desk.scrolled_up(long());
        let (_, said) = act(&mut desk);
        let Some(Up::Get { id, get: Get::Older { before, count, .. } }) = said.into_iter().next() else { panic!() };
        let mut items = page(before.saturating_sub(count.into()).max(1), before - 1);
        items.reverse();
        let start = Instant::now();
        desk.hear(ROAD, Down::Got { id, got: Ok(Got::Older { items, older: before > 301 }) });
        act(&mut desk);
        pages.push(us(start));
    }
    println!("all {ITEMS} items of it, a page of 300 at a time: {} pages, {}", pages.len(), spread(pages.clone()));
    println!("memory for all of it, {} rows: {:.1} MB", desk.rows(long()), mb(from));

    let (mut at, mut times, mut draws) = (0, vec![], vec![]);
    for n in 0..PIECES {
        let text = format!(" word{}", n % 10);
        let len = text.len() as u64;
        let down = Down::Grow { thing: long(), item: item(ITEMS).id, at, text };
        let start = Instant::now();
        desk.time(T + n as i64);
        desk.hear(ROAD, down);
        black_box(desk.take());
        times.push(us(start));
        at += len;
        let start = Instant::now();
        black_box(desk.row(long(), desk.rows(long()) - 1));
        draws.push(us(start));
    }
    println!("a streamed piece, in and out: {}", spread(times));
    println!("its row again: {}", spread(draws));

    let mut times = vec![];
    for n in 0..500 {
        let Row::Thing(mut thing) = rows().swap_remove(SPACES + 7) else { panic!() };
        let work = if n % 2 == 0 { Work::Read } else { Work::Write };
        (thing.rev, thing.mark) = (10_000 + n, Mark::Working { work });
        let start = Instant::now();
        desk.hear(ROAD, Down::Rows { rev: 10_000 + n, rows: vec![Row::Thing(thing)], anew: false });
        black_box(desk.take());
        times.push(us(start));
    }
    println!("another thread's mark changes: {}", spread(times));

    let mut times = vec![];
    for _ in 0..500 {
        let start = Instant::now();
        let all = desk.threads().iter().take(40);
        black_box(
            all.filter_map(|t| Some(desk.entry(*t)?.name.len() + desk.project_at(*t)?.name.len())).sum::<usize>(),
        );
        black_box((desk.tabs().len(), desk.paper(long()).hint));
        times.push(us(start));
    }
    println!("the list, the tabs and the box, asked once: {}", spread(times));

    // Everything at once: the whole thread from the beginning, as when it takes the place of a loaded one after an old copy.
    let items = page(1, ITEMS);
    let start = Instant::now();
    desk.hear(ROAD, Down::Items { thing: long(), rev: ITEMS, items, older: Some(false), anew: true });
    act(&mut desk);
    println!("all {ITEMS} items in one answer: {:.1} ms", us(start) / 1e3);
}
